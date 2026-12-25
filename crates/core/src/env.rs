//! 运行环境。所有路径都从这里取，测试时可以整体换到一个临时目录。

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone)]
pub struct Env {
    pub home: PathBuf,
    pub tmp: PathBuf,
    pub uid: u32,
    /// 扫尾自己的数据：暂存区、增长记录。
    pub data_dir: PathBuf,
    /// 存出成果的目录。
    pub archive_dir: PathBuf,
    /// 装应用的位置。
    pub app_dirs: Vec<PathBuf>,
    /// 当前时间（Unix 秒）。测试时可以拨快。
    pub now: i64,
}

impl Env {
    /// 真实环境。设了 `SAOWEI_ROOT` 时，全部路径换到那个目录下，用来演示和测试。
    pub fn detect() -> Result<Self, String> {
        let now = unix_now();
        if let Some(root) = std::env::var_os("SAOWEI_ROOT") {
            let root = std::fs::canonicalize(&root).map_err(|e| {
                crate::tr!(
                    "SAOWEI_ROOT 指向的目录打不开：{e}",
                    "Can't open the SAOWEI_ROOT folder: {e}"
                )
            })?;
            // 演示用的文件都是刚建的，把时间拨快，它们才会显示成旧文件。
            let days: i64 = std::env::var("SAOWEI_DAYS")
                .ok()
                .and_then(|d| d.parse().ok())
                .unwrap_or(0);
            return Ok(Self::rooted(&root, now + days * 86400));
        }
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .ok_or(crate::tr!("找不到用户目录", "Can't find your home folder"))?;
        Ok(Self {
            data_dir: home.join("Library/Application Support/Saowei"),
            archive_dir: home.join(crate::i18n::pick("扫尾存档", "Saowei Archive")),
            app_dirs: vec![PathBuf::from("/Applications"), home.join("Applications")],
            home,
            tmp: PathBuf::from("/private/tmp"),
            uid: uid(),
            now,
        })
    }

    pub fn rooted(root: &Path, now: i64) -> Self {
        let home = root.join("home");
        Self {
            data_dir: home.join("Library/Application Support/Saowei"),
            archive_dir: home.join(crate::i18n::pick("扫尾存档", "Saowei Archive")),
            app_dirs: vec![home.join("Applications")],
            home,
            tmp: root.join("tmp"),
            uid: uid(),
            now,
        }
    }

    pub fn expand(&self, template: &str) -> PathBuf {
        PathBuf::from(
            template
                .replace("{home}", &self.home.to_string_lossy())
                .replace("{tmp}", &self.tmp.to_string_lossy())
                .replace("{uid}", &self.uid.to_string()),
        )
    }

    /// 显示用的路径，用户目录写成 `~`。
    pub fn display(&self, path: &Path) -> String {
        match path.strip_prefix(&self.home) {
            Ok(rest) => format!("~/{}", rest.display()),
            Err(_) => path.display().to_string(),
        }
    }
}

/// 扫尾存放自己数据的目录。
pub fn data_dir() -> Option<PathBuf> {
    let home = match std::env::var_os("SAOWEI_ROOT") {
        Some(root) => std::fs::canonicalize(root).ok()?.join("home"),
        None => std::env::var_os("HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())?,
    };
    Some(home.join("Library/Application Support/Saowei"))
}

pub fn uid() -> u32 {
    // SAFETY: getuid 没有前置条件，也不会失败。
    unsafe { libc::getuid() }
}

pub fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// 本地时间，格式 `2026-12-25 11.30`，可以直接当文件名。
pub fn local_stamp(ts: i64) -> String {
    let t = ts as libc::time_t;
    // SAFETY: tm 由 localtime_r 写入，两个指针都指向有效的本地变量。
    let tm = unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&t, &mut tm);
        tm
    };
    format!(
        "{:04}-{:02}-{:02} {:02}.{:02}",
        tm.tm_year + 1900,
        tm.tm_mon + 1,
        tm.tm_mday,
        tm.tm_hour,
        tm.tm_min
    )
}

/// 磁盘容量：（可用，总量），单位字节。
pub fn disk_space(path: &Path) -> Option<(u64, u64)> {
    use std::os::unix::ffi::OsStrExt;
    let c = std::ffi::CString::new(path.as_os_str().as_bytes()).ok()?;
    // SAFETY: c 是以 0 结尾的路径，st 由 statfs 写入，只在返回 0 时读取。
    unsafe {
        let mut st: libc::statfs = std::mem::zeroed();
        if libc::statfs(c.as_ptr(), &mut st) != 0 {
            return None;
        }
        let block = st.f_bsize as u64;
        Some((st.f_bavail * block, st.f_blocks * block))
    }
}
