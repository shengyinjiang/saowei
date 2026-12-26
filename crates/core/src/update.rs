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

impl Work {
    /// 卸下安装包，返回卸干净了没有。
    fn unmount(&self) -> bool {
        let mounted = || self.mount().join("Applications").symlink_metadata().is_ok();
        if mounted() {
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
        !mounted()
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        // 没卸下来就不删，免得删到安装包里去。
        if self.unmount() {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
}

const WORK: &str = ".saowei-update-";

/// 上次没走完就退出的，留下的临时文件夹清掉。还在运行的那个不动。
fn sweep(parent: &Path) {
    for e in fs::read_dir(parent).into_iter().flatten().flatten() {
        let name = e.file_name();
        let pid = name
            .to_str()
            .and_then(|n| n.strip_prefix(WORK))
            .and_then(|p| p.parse::<i32>().ok());
        // SAFETY: 信号 0 只查进程在不在，不发送信号。
        if pid.is_some_and(|p| p > 0 && unsafe { libc::kill(p, 0) } != 0) {
            drop(Work(e.path()));
        }
    }
}

/// 下载并核对好的新版，等着换上。丢掉它就会删掉临时文件。
pub struct Ready {
    work: Work,
    app: PathBuf,
    pub version: String,
}

impl Ready {
    /// 换上新版。`now` 是正在运行的版本；应用已经被换过就不再动它。
    pub fn swap(self, now: &str) -> Result<(), String> {
        if plist(&self.app, "CFBundleShortVersionString").as_deref() != Some(now) {
            return Err(crate::tr!(
                "扫尾已经换过版本，重新打开就好",
                "Saowei was already replaced. Just reopen it"
            ));
        }
        swap(&self.work.0.join("new.app"), &self.app)
            .map_err(|e| crate::tr!("换不成新版：{e}", "Couldn't replace the app: {e}"))
    }
}

/// 下载、核对，放在应用旁边等着换。现在的应用不动。
pub fn prepare(app: &Path, new: &Release, tell: &mut dyn FnMut(Step)) -> Result<Ready, String> {
    // 临时文件夹放在应用旁边：在同一个磁盘上，最后才能一下子换过去。
    let parent = app.parent().unwrap_or(app);
    sweep(parent);
    let work = Work(parent.join(format!("{WORK}{}", std::process::id())));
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
    // 可能要等很久才换，安装包先卸下、删掉。
    if work.unmount() {
        let _ = fs::remove_file(&dmg);
    }
    Ok(Ready {
        work,
        app: app.to_path_buf(),
        version: new.version.clone(),
    })
}

/// 自动更新开着没有。默认关。
pub fn auto() -> bool {
    crate::i18n::saved("update").as_deref() == Some("auto")
}

pub fn set_auto(on: bool) -> Result<(), String> {
    crate::i18n::save("update", if on { "auto" } else { "manual" })
}

/// 离上次自动检查满一天没有。时间就是这个空文件的修改时间。
pub fn due(data_dir: &Path) -> bool {
    let last = fs::metadata(data_dir.join(CHECKED)).and_then(|m| m.modified()).ok();
    // 算不出隔了多久（比如系统时间调回去了），就当作该检查了。
    last.and_then(|t| t.elapsed().ok())
        .is_none_or(|d| d >= Duration::from_secs(24 * 3600))
}

pub fn checked(data_dir: &Path) {
    let _ = fs::create_dir_all(data_dir).and_then(|()| fs::write(data_dir.join(CHECKED), ""));
}

const CHECKED: &str = "上次检查更新";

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
        if plist(app, key).as_deref() != Some(want) {
            return Err(wrong(String::new()));
        }
    }
    Ok(())
}

fn plist(app: &Path, key: &str) -> Option<String> {
    let out = Command::new("/usr/bin/plutil")
        .args(["-extract", key, "raw", "-o", "-"])
        .arg(app.join("Contents/Info.plist"))
        .output()
        .ok()
        .filter(|o| o.status.success())?;
    Some(String::from_utf8_lossy(&out.stdout).trim().to_owned())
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
    fn checks_once_a_day() {
        let dir = tempfile::tempdir().unwrap();
        assert!(due(dir.path()));
        checked(dir.path());
        assert!(!due(dir.path()));
        let f = fs::File::options().write(true).open(dir.path().join(CHECKED)).unwrap();
        f.set_modified(std::time::SystemTime::now() - Duration::from_secs(25 * 3600))
            .unwrap();
        assert!(due(dir.path()));
    }

    #[test]
    fn sweeps_only_dead_leftovers() {
        let dir = tempfile::tempdir().unwrap();
        let mut child = Command::new("/usr/bin/true").spawn().unwrap();
        child.wait().unwrap();
        let dead = dir.path().join(format!("{WORK}{}", child.id()));
        let alive = dir.path().join(format!("{WORK}{}", std::process::id()));
        let other = dir.path().join(format!("{WORK}x"));
        for d in [&dead, &alive, &other] {
            fs::create_dir(d).unwrap();
        }
        sweep(dir.path());
        assert!(!dead.exists() && alive.exists() && other.exists());
    }

    #[test]
    fn swaps_only_the_running_version() {
        let dir = tempfile::tempdir().unwrap();
        let make = |app: &Path, v: &str| {
            fs::create_dir_all(app.join("Contents")).unwrap();
            let text = format!(
                "<plist version=\"1.0\"><dict><key>CFBundleShortVersionString</key><string>{v}</string></dict></plist>"
            );
            fs::write(app.join("Contents/Info.plist"), text).unwrap();
        };
        let app = dir.path().join("扫尾.app");
        make(&app, "26.1.1");
        for (now, after) in [("26.1.0", "26.1.1"), ("26.1.1", "26.1.2")] {
            let work = Work(dir.path().join("work"));
            make(&work.0.join("new.app"), "26.1.2");
            let ready = Ready {
                work,
                app: app.clone(),
                version: "26.1.2".into(),
            };
            assert_eq!(ready.swap(now).is_ok(), now == "26.1.1");
            assert_eq!(plist(&app, "CFBundleShortVersionString").unwrap(), after);
            assert!(!dir.path().join("work").exists());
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
