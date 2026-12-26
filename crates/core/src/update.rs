//! 更新：从 GitHub 下载新版，核对后换掉现在的应用。只有用户点了才联网，不发送任何数据。

use std::ffi::CString;
use std::fs;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

const API: &str = "https://api.github.com/repos/shengyinjiang/saowei/releases/latest";
pub const RELEASES: &str = "https://github.com/shengyinjiang/saowei/releases";
const BUNDLE: &str = "app.saowei.mac";
/// 安装包现在 5M 左右。大得离谱的不下载。
const MOST: u64 = 200 << 20;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    pub size: u64,
    /// GitHub 算好的安装包校验值，下载完用它核对。
    pub sha256: String,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Step {
    /// 下载了多少，0 到 1。
    Download(f64),
    Install,
}

/// 最新发布的一版。连不上或者内容不对时返回 None。
pub fn latest() -> Option<Release> {
    let out = Command::new("/usr/bin/curl")
        .args(["-fsS", "--proto", "=https", "-m", "15", API])
        .output()
        .ok()
        .filter(|o| o.status.success())?;
    parse(&out.stdout)
}

fn parse(json: &[u8]) -> Option<Release> {
    let v: serde_json::Value = serde_json::from_slice(json).ok()?;
    let version = v["tag_name"].as_str()?.trim_start_matches('v').to_owned();
    if numbers(&version).is_empty() {
        return None;
    }
    let name = format!("Saowei-{version}.dmg");
    let file = v["assets"].as_array()?.iter().find(|a| a["name"] == name.as_str())?;
    let sha256 = file["digest"].as_str()?.strip_prefix("sha256:")?.to_lowercase();
    let good = sha256.len() == 64 && sha256.bytes().all(|b| b.is_ascii_hexdigit());
    good.then_some(Release {
        version,
        size: file["size"].as_u64()?,
        sha256,
    })
}

/// 版本号拆成数字来比。不是纯数字的版本号当作没有。
pub fn numbers(v: &str) -> Vec<u32> {
    let all: Option<Vec<u32>> = v.split('.').map(|n| n.parse().ok()).collect();
    all.unwrap_or_default()
}

/// 正在运行的是哪个应用。从安装包里直接打开的、没打包的，都不能自己更新。
pub fn bundle(exe: &Path) -> Result<PathBuf, String> {
    let app = exe
        .ancestors()
        .nth(3)
        .filter(|a| a.extension().is_some_and(|e| e == "app") && exe.starts_with(a.join("Contents/MacOS")));
    match app {
        Some(a) if !a.starts_with("/Volumes") && !a.components().any(|c| c.as_os_str() == "AppTranslocation") => {
            Ok(a.to_path_buf())
        }
        _ => Err(crate::tr!(
            "先把扫尾拖进“应用程序”，再更新",
            "Move Saowei to the Applications folder first, then update"
        )),
    }
}

/// 临时文件夹。用完卸下安装包、删掉自己，换下来的旧版也在里面。
struct Work(PathBuf);

impl Work {
    fn mount(&self) -> PathBuf {
        self.0.join("mnt")
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        if self.mount().join("Applications").symlink_metadata().is_ok() {
            let _ = run(
                "/usr/bin/hdiutil",
                &[
                    "detach".as_ref(),
                    "-quiet".as_ref(),
                    "-force".as_ref(),
                    self.mount().as_path(),
                ],
            );
        }
        // 没卸下来就不删，免得删到安装包里去。
        if self.mount().join("Applications").symlink_metadata().is_err() {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
}

/// 下载、核对、替换。中间任何一步不对，现在的应用都保持原样。
pub fn install(app: &Path, new: &Release, tell: &mut dyn FnMut(Step)) -> Result<(), String> {
    // 临时文件夹放在应用旁边：在同一个磁盘上，最后才能一下子换过去。
    let parent = app.parent().unwrap_or(app);
    let work = Work(parent.join(format!(".saowei-update-{}", std::process::id())));
    fs::create_dir_all(work.mount()).map_err(|e| {
        crate::tr!(
            "没有权限改“{}”：{e}",
            "No permission to change “{}”: {e}",
            parent.display()
        )
    })?;
    let dmg = work.0.join("new.dmg");
    download(new, &dmg, tell)?;
    tell(Step::Install);
    check_sum(&dmg, &new.sha256)?;

    run(
        "/usr/bin/hdiutil",
        &[
            "attach".as_ref(),
            "-quiet".as_ref(),
            "-nobrowse".as_ref(),
            "-readonly".as_ref(),
            "-mountpoint".as_ref(),
            work.mount().as_path(),
            dmg.as_path(),
        ],
    )
    .map_err(|e| crate::tr!("安装包打不开：{e}", "Can't open the installer: {e}"))?;
    let fresh = work.0.join("new.app");
    run("/usr/bin/ditto", &[&work.mount().join("扫尾.app"), &fresh])
        .map_err(|e| crate::tr!("新版没复制过来：{e}", "Couldn't copy the new version: {e}"))?;
    verify(&fresh, &new.version)?;
    swap(&fresh, app).map_err(|e| crate::tr!("换不成新版：{e}", "Couldn't replace the app: {e}"))
}

fn download(new: &Release, to: &Path, tell: &mut dyn FnMut(Step)) -> Result<(), String> {
    let failed = || crate::tr!("没下载成，检查一下网络", "The download failed. Check your connection");
    if new.size == 0 || new.size > MOST {
        return Err(failed());
    }
    let v = &new.version;
    let mut curl = Command::new("/usr/bin/curl")
        .args(["-fsSL", "--proto", "=https", "--proto-redir", "=https"])
        // 连不上，或者半分钟都几乎没有进展，就算失败。
        .args(["--connect-timeout", "15", "--speed-limit", "1000", "--speed-time", "30"])
        .args(["--max-filesize", &MOST.to_string(), "-o"])
        .arg(to)
        .arg(format!("{RELEASES}/download/v{v}/Saowei-{v}.dmg"))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| failed())?;
    loop {
        let have = fs::metadata(to).map_or(0, |m| m.len());
        tell(Step::Download((have as f64 / new.size as f64).min(1.0)));
        match curl.try_wait() {
            Ok(None) => std::thread::sleep(Duration::from_millis(100)),
            Ok(Some(s)) if s.success() => return Ok(()),
            _ => return Err(failed()),
        }
    }
}

fn check_sum(file: &Path, want: &str) -> Result<(), String> {
    let out = Command::new("/usr/bin/shasum").args(["-a", "256"]).arg(file).output();
    let have = out
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default();
    // 文件名里有特殊字符时，shasum 会在最前面加一个反斜杠。
    if have.trim_start_matches('\\').split_whitespace().next() == Some(want) {
        return Ok(());
    }
    Err(crate::tr!(
        "下载的文件不对，没有安装",
        "The downloaded file is wrong, so it wasn't installed"
    ))
}

/// 签名完整，确实是扫尾，也确实是要装的那一版。
fn verify(app: &Path, version: &str) -> Result<(), String> {
    let wrong = |_| {
        crate::tr!(
            "新版没通过检查，没有安装",
            "The new version failed a check, so it wasn't installed"
        )
    };
    run(
        "/usr/bin/codesign",
        &["--verify".as_ref(), "--deep".as_ref(), "--strict".as_ref(), app],
    )
    .map_err(wrong)?;
    for (key, want) in [("CFBundleIdentifier", BUNDLE), ("CFBundleShortVersionString", version)] {
        let out = Command::new("/usr/bin/plutil")
            .args(["-extract", key, "raw", "-o", "-"])
            .arg(app.join("Contents/Info.plist"))
            .output();
        if !out.is_ok_and(|o| o.status.success() && String::from_utf8_lossy(&o.stdout).trim() == want) {
            return Err(wrong(String::new()));
        }
    }
    Ok(())
}

/// 两个位置一次对调，中途断电也不会两个都没有。
fn swap(a: &Path, b: &Path) -> std::io::Result<()> {
    let c = |p: &Path| CString::new(p.as_os_str().as_bytes()).map_err(std::io::Error::other);
    let (a, b) = (c(a)?, c(b)?);
    // SAFETY: 两个指针都指向有效的、以 0 结尾的字符串。
    if unsafe { libc::renamex_np(a.as_ptr(), b.as_ptr(), libc::RENAME_SWAP) } == 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

fn run(program: &str, args: &[&Path]) -> Result<(), String> {
    let out = Command::new(program).args(args).output().map_err(|e| e.to_string())?;
    if out.status.success() {
        return Ok(());
    }
    Err(String::from_utf8_lossy(&out.stderr).trim().to_owned())
}

/// 等现在这个退出，再打开新版。`keep` 里的环境变量带过去，演示和测试时用。
pub fn reopen(app: &Path, keep: &[(String, String)]) -> std::io::Result<()> {
    use std::os::unix::process::CommandExt;
    let mut sh = Command::new("/bin/sh");
    sh.args([
        "-c",
        "while kill -0 \"$1\" 2>/dev/null; do sleep 0.1; done; shift; exec /usr/bin/open -n \"$@\"",
        "sh",
    ])
    .arg(std::process::id().to_string());
    for (k, v) in keep {
        sh.arg("--env").arg(format!("{k}={v}"));
    }
    sh.arg(app)
        .args(["--args", "--updated"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn newer_versions() {
        assert!(numbers("26.1226.1") > numbers("26.1225.2"));
        assert!(numbers("26.1225.10") > numbers("26.1225.9"));
        assert!(numbers("27.101.1") > numbers("26.1231.3"));
        assert!(numbers("26.1225.2") <= numbers("26.1225.2"));
        assert!(numbers("<b>1</b>").is_empty() && numbers("").is_empty());
    }

    #[test]
    fn reads_the_release() {
        let sum = "a".repeat(64);
        let json = |tag: &str, file: &str, digest: &str| {
            format!(
                r#"{{"tag_name":"{tag}","assets":[{{"name":"x"}},{{"name":"{file}","size":5,"digest":"{digest}"}}]}}"#
            )
        };
        let ok = parse(json("v26.1.2", "Saowei-26.1.2.dmg", &format!("sha256:{sum}")).as_bytes()).unwrap();
        assert_eq!((ok.version.as_str(), ok.size, ok.sha256), ("26.1.2", 5, sum.clone()));
        // 版本号不对、没有对应的安装包、没有校验值，都当作没有新版
        for bad in [
            json("v../x", "Saowei-../x.dmg", &format!("sha256:{sum}")),
            json("v26.1.2", "Saowei-26.1.1.dmg", &format!("sha256:{sum}")),
            json("v26.1.2", "Saowei-26.1.2.dmg", "sha256:abc"),
            json("v26.1.2", "Saowei-26.1.2.dmg", ""),
        ] {
            assert_eq!(parse(bad.as_bytes()), None, "{bad}");
        }
    }

    #[test]
    fn only_installed_apps_update() {
        let ok = bundle(Path::new("/Applications/扫尾.app/Contents/MacOS/saowei-app"));
        assert_eq!(ok.unwrap(), Path::new("/Applications/扫尾.app"));
        for bad in [
            "/Volumes/扫尾/扫尾.app/Contents/MacOS/saowei-app",
            "/private/var/folders/x/AppTranslocation/y/d/扫尾.app/Contents/MacOS/saowei-app",
            "/Users/me/saowei/target/release/saowei-app",
        ] {
            assert!(bundle(Path::new(bad)).is_err(), "{bad}");
        }
    }

    #[test]
    fn swaps_and_checks() {
        let dir = tempfile::tempdir().unwrap();
        let (a, b) = (dir.path().join("旧"), dir.path().join("新"));
        fs::create_dir(&a).unwrap();
        fs::create_dir(&b).unwrap();
        fs::write(a.join("x"), "旧").unwrap();
        fs::write(b.join("x"), "新").unwrap();
        swap(&b, &a).unwrap();
        assert_eq!(fs::read_to_string(a.join("x")).unwrap(), "新");
        assert_eq!(fs::read_to_string(b.join("x")).unwrap(), "旧");
        assert!(swap(&dir.path().join("没有"), &a).is_err());
        assert_eq!(fs::read_to_string(a.join("x")).unwrap(), "新");

        let f = dir.path().join("f");
        fs::write(&f, "abc").unwrap();
        let sum = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert!(check_sum(&f, sum).is_ok());
        assert!(check_sum(&f, &"0".repeat(64)).is_err());
        assert!(verify(&a, "1").is_err());
    }
}
