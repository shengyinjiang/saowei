//! 读目录大小。只看文件的元数据，不读内容，不跟随符号链接，不跨磁盘。

use std::collections::HashMap;
use std::ffi::{CString, OsString};
use std::fs::{self, Metadata};
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};

/// 再多就互相堵着，反而更慢。
const THREADS: usize = 4;

/// 几个线程一起做，结果按原来的顺序排好。
pub fn together<T: Sync, R: Send>(items: &[T], work: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let next = AtomicUsize::new(0);
    let mut all: Vec<(usize, R)> = std::thread::scope(|s| {
        let run = || {
            let mut mine = Vec::new();
            loop {
                let n = next.fetch_add(1, Ordering::Relaxed);
                let Some(item) = items.get(n) else { return mine };
                mine.push((n, work(item)));
            }
        };
        let jobs: Vec<_> = (0..items.len().min(THREADS)).map(|_| s.spawn(run)).collect();
        jobs.into_iter()
            .flat_map(|j| j.join().unwrap_or_else(|e| std::panic::resume_unwind(e)))
            .collect()
    });
    all.sort_by_key(|(n, _)| *n);
    all.into_iter().map(|(_, r)| r).collect()
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Usage {
    /// 占用的磁盘块，和 du 一致。
    pub bytes: u64,
    /// 删掉后真正能腾出的空间：扣掉和别处共享的部分（APFS 克隆、硬链接）。
    pub reclaim: u64,
    pub files: u64,
    /// 最近一次改动（Unix 秒）。
    pub newest: i64,
    /// 没有权限读的条目数。
    pub unreadable: u64,
}

impl Usage {
    pub fn add(&mut self, o: Usage) {
        self.bytes += o.bytes;
        self.reclaim += o.reclaim;
        self.files += o.files;
        self.newest = self.newest.max(o.newest);
        self.unreadable += o.unreadable;
    }
}

fn touched(m: &Metadata) -> i64 {
    // 下载和解压会保留旧的修改时间，所以同时看状态变更时间。
    m.mtime().max(m.ctime())
}

/// 逐个访问目录里的条目。返回读不了的条目数。
pub fn walk(root: &Path, visit: &mut dyn FnMut(&Path, &Metadata)) -> u64 {
    let Ok(top) = fs::symlink_metadata(root) else {
        return 1;
    };
    visit(root, &top);
    if !top.is_dir() {
        return 0;
    }
    let dev = top.dev();
    let mut unreadable = 0;
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            unreadable += 1;
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(m) = fs::symlink_metadata(&path) else {
                unreadable += 1;
                continue;
            };
            visit(&path, &m);
            if m.is_dir() && m.dev() == dev {
                stack.push(path);
            }
        }
    }
    unreadable
}

/// 文件夹里的一项。
pub struct Entry {
    pub name: OsString,
    pub dir: bool,
    /// 普通文件或文件夹以外的，比如符号链接。
    pub special: bool,
    /// 别的磁盘挂在这里。
    pub mount: bool,
    pub ino: u64,
    /// 有几个硬链接。文件夹总是 1。
    pub links: u64,
    pub mtime: i64,
    pub ctime: i64,
    /// 占用的空间。文件夹自身不算，是 0。
    pub bytes: u64,
    /// 删掉它真正能腾出的空间。
    pub private: Option<u64>,
}

/// 文件夹里的每一项，和读不到的有几项。
pub fn list(dir: &Path) -> io::Result<(Vec<Entry>, u64)> {
    match list_bulk(dir) {
        // 有的外接磁盘不支持批量问，就逐个问。
        Err(e) if matches!(e.raw_os_error(), Some(libc::ENOTSUP | libc::EINVAL)) => list_slow(dir),
        all => all,
    }
}

fn list_slow(dir: &Path) -> io::Result<(Vec<Entry>, u64)> {
    let dev = fs::symlink_metadata(dir)?.dev();
    let mut failed = 0;
    let mut out = Vec::new();
    for e in fs::read_dir(dir)?.flatten() {
        let path = e.path();
        let Ok(m) = fs::symlink_metadata(&path) else {
            failed += 1;
            continue;
        };
        let bytes = if m.is_dir() { 0 } else { m.blocks() * 512 };
        out.push(Entry {
            name: e.file_name(),
            dir: m.is_dir(),
            special: !m.is_dir() && !m.is_file(),
            mount: m.dev() != dev,
            ino: m.ino(),
            links: if m.is_dir() { 1 } else { m.nlink() },
            mtime: m.mtime(),
            ctime: m.ctime(),
            bytes,
            private: (m.is_file() && bytes >= 64 * 1024)
                .then(|| private_size(&path))
                .flatten(),
        });
    }
    Ok((out, failed))
}

/// 一次问出整个文件夹里每一项的名字、大小和时间，比逐个问快得多。
fn list_bulk(dir: &Path) -> io::Result<(Vec<Entry>, u64)> {
    const COMMON: u32 = 0x8000_0000 | 0x2000_0000 | 0x1 | 0x8 | 0x400 | 0x800 | 0x0200_0000;
    const DIR_MOUNT: u32 = 0x4;
    const FILE_LINKS: u32 = 0x1;
    const FILE_ALLOC: u32 = 0x400;
    const PRIVATE: u32 = 0x8;
    const OPTIONS: u64 = 0x1 | 0x20;
    const VREG: u32 = 1;
    const VDIR: u32 = 2;
    let file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
        .open(dir)?;
    let mut want = libc::attrlist {
        bitmapcount: 5,
        reserved: 0,
        commonattr: COMMON,
        volattr: 0,
        dirattr: DIR_MOUNT,
        fileattr: FILE_LINKS | FILE_ALLOC,
        forkattr: PRIVATE,
    };
    let mut out = Vec::new();
    let mut failed = 0;
    let mut buf = vec![0u64; 8192];
    loop {
        // SAFETY: want 和 buf 在调用期间有效，长度是 buf 的实际字节数；内核只往里面写。
        let n = unsafe {
            libc::getattrlistbulk(
                file.as_raw_fd(),
                (&raw mut want).cast(),
                buf.as_mut_ptr().cast(),
                buf.len() * 8,
                OPTIONS,
            )
        };
        if n < 0 {
            return Err(io::Error::last_os_error());
        }
        if n == 0 {
            return Ok((out, failed));
        }
        // SAFETY: u64 的缓冲区可以按字节读，长度不变。
        let mut rest = unsafe { std::slice::from_raw_parts(buf.as_ptr().cast::<u8>(), buf.len() * 8) };
        for _ in 0..n {
            let size = u32::from_ne_bytes(rest[..4].try_into().unwrap_or_default()) as usize;
            let (one, after) = rest.split_at(size);
            rest = after;
            // 先是实际给了哪些，再按顺序排着各个值。没给的不占位置。
            let mut r = Fields(one, 4);
            let (common, _, dirs, files, fork) = (r.u32(), r.u32(), r.u32(), r.u32(), r.u32());
            let error = if common & 0x2000_0000 != 0 { r.u32() } else { 0 };
            let at = r.1;
            let (offset, len) = (r.u32() as usize, r.u32() as usize);
            let name = one[at + offset..at + offset + len.saturating_sub(1)].to_vec();
            if error != 0 {
                failed += 1;
                continue;
            }
            let kind = r.u32();
            let mtime = r.u64() as i64;
            r.u64();
            let ctime = r.u64() as i64;
            r.u64();
            let ino = r.u64();
            let mount = dirs & DIR_MOUNT != 0 && r.u32() & 1 != 0;
            let links = if files & FILE_LINKS != 0 { r.u32() } else { 1 };
            let bytes = if files & FILE_ALLOC != 0 { r.u64() } else { 0 };
            out.push(Entry {
                name: OsString::from_vec(name),
                dir: kind == VDIR,
                special: kind != VDIR && kind != VREG,
                mount,
                ino,
                links: u64::from(links),
                mtime,
                ctime,
                bytes,
                private: (fork & PRIVATE != 0).then(|| r.u64()),
            });
        }
    }
}

/// 按顺序读出一个个值。
struct Fields<'a>(&'a [u8], usize);

impl Fields<'_> {
    fn u32(&mut self) -> u32 {
        self.1 += 4;
        u32::from_ne_bytes(self.0[self.1 - 4..self.1].try_into().unwrap_or_default())
    }

    fn u64(&mut self) -> u64 {
        self.1 += 8;
        u64::from_ne_bytes(self.0[self.1 - 8..self.1].try_into().unwrap_or_default())
    }
}

pub fn measure(root: &Path) -> Usage {
    let Ok(top) = fs::symlink_metadata(root) else {
        return Usage {
            unreadable: 1,
            ..Usage::default()
        };
    };
    if !top.is_dir() {
        return measure_slow(root);
    }
    let bytes = top.blocks() * 512;
    let mut u = Usage {
        bytes,
        reclaim: bytes,
        newest: touched(&top),
        ..Usage::default()
    };
    // 硬链接：同一个文件只算一次；只有全部链接都在这个目录里，删掉才真的腾出空间。
    let mut links: HashMap<u64, (u64, u64, u64)> = HashMap::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok((entries, failed)) = list(&dir) else {
            u.unreadable += 1;
            continue;
        };
        u.unreadable += failed;
        for e in entries {
            u.newest = u.newest.max(e.mtime).max(e.ctime);
            if e.dir {
                if !e.mount {
                    stack.push(dir.join(&e.name));
                }
                continue;
            }
            u.files += 1;
            // 很小的文件不值得算共享了多少。
            let shared = !e.special && e.bytes >= 64 * 1024;
            let free = e.private.filter(|_| shared).map_or(e.bytes, |p| p.min(e.bytes));
            if e.links > 1 {
                let l = links.entry(e.ino).or_insert((0, e.links, free));
                l.0 += 1;
                if l.0 == 1 {
                    u.bytes += e.bytes;
                }
            } else {
                u.bytes += e.bytes;
                u.reclaim += free;
            }
        }
    }
    u.reclaim += links
        .values()
        .filter(|(seen, total, _)| seen >= total)
        .map(|(_, _, f)| f)
        .sum::<u64>();
    u
}

/// 目录里的每一项都看一遍，只要大小时用它。单个文件就看它自己。返回读不到的有几处。
pub fn each(root: &Path, visit: &mut dyn FnMut(&Entry)) -> u64 {
    let Ok(top) = fs::symlink_metadata(root) else { return 1 };
    if !top.is_dir() {
        visit(&Entry {
            name: root.file_name().unwrap_or_default().to_owned(),
            dir: false,
            special: !top.is_file(),
            mount: false,
            ino: top.ino(),
            links: top.nlink(),
            mtime: top.mtime(),
            ctime: top.ctime(),
            bytes: top.blocks() * 512,
            private: None,
        });
        return 0;
    }
    let mut unreadable = 0;
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok((entries, failed)) = list(&dir) else {
            unreadable += 1;
            continue;
        };
        unreadable += failed;
        for e in entries {
            visit(&e);
            if e.dir && !e.mount {
                stack.push(dir.join(&e.name));
            }
        }
    }
    unreadable
}

/// 逐个文件问。单个文件用它，测试里也拿它核对。
pub fn measure_slow(root: &Path) -> Usage {
    let mut u = Usage::default();
    // 硬链接：同一个文件只算一次；只有全部链接都在这个目录里，删掉才真的腾出空间。
    let mut links: HashMap<(u64, u64), (u64, u64, u64)> = HashMap::new();
    u.unreadable = walk(root, &mut |path, m| {
        u.newest = u.newest.max(touched(m));
        let bytes = m.blocks() * 512;
        if m.is_dir() {
            u.bytes += bytes;
            u.reclaim += bytes;
            return;
        }
        u.files += 1;
        let free = if m.is_file() && bytes >= 64 * 1024 {
            private_size(path).map_or(bytes, |p| p.min(bytes))
        } else {
            bytes
        };
        if m.nlink() > 1 {
            let e = links.entry((m.dev(), m.ino())).or_insert((0, m.nlink(), free));
            e.0 += 1;
            if e.0 == 1 {
                u.bytes += bytes;
            }
        } else {
            u.bytes += bytes;
            u.reclaim += free;
        }
    });
    u.reclaim += links
        .values()
        .filter(|(seen, total, _)| seen >= total)
        .map(|(_, _, f)| f)
        .sum::<u64>();
    u
}

/// APFS 上只属于这个文件、没有和克隆副本共享的字节数。
pub fn private_size(path: &Path) -> Option<u64> {
    const ATTR_CMN_RETURNED_ATTRS: u32 = 0x8000_0000;
    const ATTR_CMNEXT_PRIVATESIZE: u32 = 0x8;
    const FSOPT_NOFOLLOW: u32 = 0x1;
    const FSOPT_ATTR_CMN_EXTENDED: u32 = 0x20;
    let c = CString::new(path.as_os_str().as_bytes()).ok()?;
    let mut list = libc::attrlist {
        bitmapcount: 5,
        reserved: 0,
        commonattr: ATTR_CMN_RETURNED_ATTRS,
        volattr: 0,
        dirattr: 0,
        fileattr: 0,
        forkattr: ATTR_CMNEXT_PRIVATESIZE,
    };
    // 返回格式：总长 u32，实际返回的属性 5 个 u32，然后是 i64。
    let mut buf = [0u32; 16];
    // SAFETY: list 和 buf 在调用期间有效，长度按 buf 的实际字节数传入。
    let rc = unsafe {
        libc::getattrlist(
            c.as_ptr(),
            (&raw mut list).cast(),
            buf.as_mut_ptr().cast(),
            std::mem::size_of_val(&buf),
            FSOPT_NOFOLLOW | FSOPT_ATTR_CMN_EXTENDED,
        )
    };
    if rc != 0 || buf[0] < 32 || buf[5] & ATTR_CMNEXT_PRIVATESIZE == 0 {
        return None;
    }
    let v = (u64::from(buf[7]) << 32 | u64::from(buf[6])) as i64;
    u64::try_from(v).ok()
}

pub fn human(bytes: u64) -> String {
    let b = bytes as f64;
    const G: f64 = 1024.0 * 1024.0 * 1024.0;
    if b >= G {
        format!("{:.1}G", b / G)
    } else if b >= 1024.0 * 1024.0 {
        format!("{:.0}M", b / 1024.0 / 1024.0)
    } else {
        format!("{:.0}K", b / 1024.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;
    use std::process::Command;

    /// 批量问和逐个问，结果必须一样。
    #[test]
    fn both_ways_agree() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("根");
        fs::create_dir_all(root.join("a/b")).unwrap();
        fs::write(root.join("a/大.bin"), vec![7u8; 300_000]).unwrap();
        fs::write(root.join("a/b/小"), "x").unwrap();
        fs::write(root.join("空"), "").unwrap();
        fs::write(dir.path().join("外面"), vec![1u8; 100_000]).unwrap();
        // 里面的两份硬链接、和外面共用的硬链接、共享空间的副本、符号链接
        fs::hard_link(root.join("a/大.bin"), root.join("a/b/同一个")).unwrap();
        fs::hard_link(dir.path().join("外面"), root.join("外面的")).unwrap();
        symlink("/", root.join("链接")).unwrap();
        let copy = Command::new("/bin/cp")
            .arg("-c")
            .args([dir.path().join("外面"), root.join("副本")])
            .status();
        assert!(copy.unwrap().success());
        // 一个文件夹里放很多，要分几次才问得完
        fs::create_dir(root.join("多")).unwrap();
        for i in 0..3000 {
            fs::write(root.join(format!("多/一个名字比较长的文件-{i}")), "x").unwrap();
        }
        let (fast, slow) = (measure(&root), measure_slow(&root));
        assert_eq!(fast, slow);
        assert_eq!(fast.files, 3007);
        assert!(fast.reclaim < fast.bytes);
        assert_eq!(measure(&root.join("空")), measure_slow(&root.join("空")));
        assert_eq!(measure(Path::new("/没有这个")).unreadable, 1);
        let (bulk, one) = (list_bulk(&root).unwrap().0, list_slow(&root).unwrap().0);
        let names = |l: &[Entry]| {
            let mut n: Vec<_> = l
                .iter()
                .map(|e| (e.name.clone(), e.dir, e.special, e.ino, e.links, e.bytes))
                .collect();
            n.sort();
            n
        };
        assert_eq!(names(&bulk), names(&one));
    }

    #[test]
    fn keeps_the_order() {
        let n: Vec<u32> = (0..500).collect();
        assert_eq!(together(&n, |x| x * 2), n.iter().map(|x| x * 2).collect::<Vec<_>>());
        assert!(together(&[] as &[u32], |x| *x).is_empty());
    }
}
