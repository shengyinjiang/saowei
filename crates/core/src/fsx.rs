//! 读目录大小。只看文件的元数据，不读内容，不跟随符号链接，不跨磁盘。

use std::collections::HashMap;
use std::ffi::CString;
use std::fs::{self, Metadata};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::Path;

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

pub fn measure(root: &Path) -> Usage {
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
