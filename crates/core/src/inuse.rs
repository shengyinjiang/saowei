//! 判断有没有程序正在用某个目录：看打开的文件、工作目录和启动命令。

use std::collections::BTreeSet;
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[derive(Debug, Default, Clone)]
pub struct InUse {
    open: BTreeSet<String>,
    args: Vec<String>,
    programs: Vec<String>,
    /// 没查成。这时一律当作在用，不清理。
    unknown: bool,
}

impl InUse {
    pub fn snapshot() -> Self {
        let (open, args, programs) = std::thread::scope(|s| {
            let a = s.spawn(open_paths);
            let b = s.spawn(|| run("/bin/ps", &["-axww", "-o", "args="], 30));
            let c = s.spawn(|| run("/bin/ps", &["-axww", "-o", "comm="], 30));
            (
                a.join().ok().flatten(),
                b.join().ok().flatten(),
                c.join().ok().flatten(),
            )
        });
        match (open, args, programs) {
            (Some(open), Some(args), Some(programs)) => Self::new(open, &args, &programs),
            _ => Self {
                unknown: true,
                ..Self::default()
            },
        }
    }

    pub fn from_text(lsof: &str, args: &str, programs: &str) -> Self {
        let open: BTreeSet<String> = lsof
            .lines()
            .filter_map(|l| l.strip_prefix('n'))
            .filter(|p| p.starts_with('/'))
            .map(str::to_owned)
            .collect();
        Self::new(open, args, programs)
    }

    fn new(open: BTreeSet<String>, args: &str, programs: &str) -> Self {
        Self {
            unknown: open.is_empty() || programs.is_empty(),
            open,
            args: args.lines().filter(|l| l.contains('/')).map(str::to_owned).collect(),
            programs: programs.lines().map(str::to_owned).collect(),
        }
    }

    /// 测试用：没有任何程序在运行。
    pub fn none() -> Self {
        Self::default()
    }

    pub fn is_unknown(&self) -> bool {
        self.unknown
    }

    pub fn uses(&self, path: &Path) -> bool {
        if self.unknown {
            return true;
        }
        let p = path.to_string_lossy();
        let inside = format!("{p}/");
        if self.open.contains(p.as_ref())
            || self
                .open
                .range(inside.clone()..)
                .next()
                .is_some_and(|x| x.starts_with(&inside))
        {
            return true;
        }
        // 命令行里可能写成 /tmp/…，它和 /private/tmp/… 是同一个目录。
        let alias = p.strip_prefix("/private").unwrap_or(&p);
        self.args.iter().any(|line| {
            line.match_indices(alias).any(|(i, m)| {
                line[i + m.len()..]
                    .chars()
                    .next()
                    .is_none_or(|c| matches!(c, '/' | ' ' | '"' | '\'' | ':' | ';' | ',' | ')'))
            })
        })
    }

    /// 应用是否开着，`app` 形如 `Claude.app`。
    pub fn app_running(&self, app: &str) -> bool {
        let needle = format!("/{app}/");
        self.unknown || self.programs.iter().any(|p| p.contains(&needle))
    }
}

fn run(program: &str, args: &[&str], seconds: u64) -> Option<String> {
    let mut child = Command::new(program)
        .args(args)
        .env("LC_ALL", "en_US.UTF-8")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut out = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        out.read_to_end(&mut buf).map(|_| buf).ok()
    });
    let deadline = Instant::now() + Duration::from_secs(seconds);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    let buf = reader.join().ok()??;
    (!buf.is_empty()).then(|| String::from_utf8_lossy(&buf).into_owned())
}

/// 直接问系统内核：每个进程打开的文件、工作目录和程序位置。
/// 不用 lsof，它在电脑忙的时候要跑几十秒。
fn open_paths() -> Option<BTreeSet<String>> {
    const LIST_FDS: i32 = 1;
    const VNODE_PATHS: i32 = 9;
    const FD_IS_FILE: u32 = 1;
    const FD_PATH: i32 = 2;
    // vnode_info 152 字节，后面跟 1024 字节的路径；文件描述符信息前面还有 24 字节。
    const INFO: usize = 152;
    const PATH: usize = 1024;
    let text = |b: &[u8]| {
        let end = b.iter().position(|c| *c == 0).unwrap_or(b.len());
        String::from_utf8_lossy(&b[..end]).into_owned()
    };
    let mut pids = vec![0i32; 16384];
    // SAFETY: 下面每次调用都按缓冲区的真实字节数传长度，只读取内核返回的部分。
    let n = unsafe { libc::proc_listallpids(pids.as_mut_ptr().cast(), (pids.len() * 4) as i32) };
    if n <= 0 {
        return None;
    }
    let mut out = BTreeSet::new();
    let mut fds = vec![0u8; 8 * 65536];
    for &pid in pids.iter().take(n as usize).filter(|p| **p > 0) {
        let mut exe = [0u8; 4096];
        // SAFETY: 同上。
        if unsafe { libc::proc_pidpath(pid, exe.as_mut_ptr().cast(), exe.len() as u32) } > 0 {
            out.insert(text(&exe));
        }
        let mut cwd = [0u8; 2 * (INFO + PATH)];
        // SAFETY: 同上。
        let got = unsafe { libc::proc_pidinfo(pid, VNODE_PATHS, 0, cwd.as_mut_ptr().cast(), cwd.len() as i32) };
        if got as usize == cwd.len() {
            out.insert(text(&cwd[INFO..INFO + PATH]));
        }
        // SAFETY: 同上。
        let got = unsafe { libc::proc_pidinfo(pid, LIST_FDS, 0, fds.as_mut_ptr().cast(), fds.len() as i32) };
        for e in fds[..got.max(0) as usize].as_chunks::<8>().0 {
            let word = |i: usize| u32::from_ne_bytes([e[i], e[i + 1], e[i + 2], e[i + 3]]);
            if word(4) != FD_IS_FILE {
                continue;
            }
            let mut f = [0u8; 24 + INFO + PATH];
            // SAFETY: 同上。
            let got =
                unsafe { libc::proc_pidfdinfo(pid, word(0) as i32, FD_PATH, f.as_mut_ptr().cast(), f.len() as i32) };
            if got as usize == f.len() {
                out.insert(text(&f[24 + INFO..]));
            }
        }
    }
    out.retain(|p| p.starts_with('/'));
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_whole_path_segments() {
        let u = InUse::from_text(
            "p1\nn/private/tmp/c/s/11/a.txt\nn/x/家/f\n",
            "node /tmp/c/s/22/preview.mjs --port 1\nnode /tmp/c/s/333\n",
            "/Applications/Claude.app/Contents/MacOS/Claude\n",
        );
        assert!(u.uses(Path::new("/private/tmp/c/s/11")));
        assert!(!u.uses(Path::new("/private/tmp/c/s/1")));
        assert!(u.uses(Path::new("/private/tmp/c/s/22")));
        assert!(u.uses(Path::new("/private/tmp/c/s/333")));
        assert!(!u.uses(Path::new("/private/tmp/c/s/33")));
        assert!(u.uses(Path::new("/x/家")));
        assert!(u.app_running("Claude.app"));
        assert!(!u.app_running("Codex.app"));
    }

    #[test]
    fn sees_own_open_file() {
        let dir = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(dir.path()).unwrap();
        let _file = std::fs::File::create(root.join("打开着.txt")).unwrap();
        let open = open_paths().unwrap();
        assert!(open.contains(root.join("打开着.txt").to_str().unwrap()));
        assert!(open.contains(std::fs::canonicalize(".").unwrap().to_str().unwrap()));
    }

    #[test]
    fn unknown_means_in_use() {
        let u = InUse::from_text("", "", "");
        assert!(u.uses(Path::new("/anything")) && u.app_running("X.app"));
    }
}
