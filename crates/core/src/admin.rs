//! 有的应用不归你所有，要管理员密码才能动。这里弹出系统的密码框，密码只有系统知道。
//! 拿到许可后只做一件事：把应用的所有者改成你。移走、放回、删除都不用管理员权限。

use std::path::Path;
use std::process::Command;

/// 把这些应用的所有者改成 `uid`，只问一次密码。改没改成，由调用的人再看一遍。
pub fn own(uid: u32, apps: &[&Path], prompt: &str) -> Result<(), String> {
    let script: Vec<String> = apps.iter().filter_map(|p| script(uid, p)).collect();
    let out = Command::new("/usr/bin/osascript")
        .args([
            "-e",
            "on run argv",
            "-e",
            "do shell script (item 1 of argv) with prompt (item 2 of argv) with administrator privileges",
            "-e",
            "end run",
        ])
        .arg(script.join("; ") + "; true")
        .arg(prompt)
        .output()
        .map_err(|e| crate::tr!("没能弹出密码框：{e}", "Couldn't ask for the password: {e}"))?;
    if out.status.success() {
        return Ok(());
    }
    let why = String::from_utf8_lossy(&out.stderr).trim().to_owned();
    if why.contains("(-128)") {
        return Err(crate::tr!("没有输入密码", "No password was entered"));
    }
    Err(crate::tr!("没有得到许可：{why}", "Permission wasn't granted: {why}"))
}

/// 以管理员身份运行的命令。先进到上级目录，核对没有被换成链接，再只改这个应用里面的。
/// 和别处共用的文件（硬链接）不改，免得动到应用外面。
fn script(uid: u32, app: &Path) -> Option<String> {
    let quote = |s: &str| format!("'{}'", s.replace('\'', r"'\''"));
    let dir = quote(app.parent()?.to_str()?);
    let name = quote(&format!("./{}", app.file_name()?.to_str()?));
    Some(format!(
        "(cd -P {dir} && [ \"$(/bin/pwd -P)\" = {dir} ] && [ -d {name} ] && [ ! -L {name} ] && \
         /usr/bin/find -x {name} ! -user {uid} \\( -type d -o -links 1 \\) -exec /usr/sbin/chown -h {uid} {{}} +)"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::{MetadataExt, symlink};

    /// 用普通身份跑真正的命令，把 chown 换成打印，看它会改哪些。
    fn touched(app: &Path) -> Vec<String> {
        let cmd = script(0, app).unwrap().replace("/usr/sbin/chown -h 0", "/bin/echo");
        let out = Command::new("/bin/sh").args(["-c", &cmd]).output().unwrap();
        let text = String::from_utf8(out.stdout).unwrap();
        let mut all: Vec<String> = text
            .split(" ./")
            .map(|s| s.trim().trim_start_matches("./").to_owned())
            .collect();
        all.retain(|s| !s.is_empty());
        all.sort();
        all
    }

    #[test]
    fn only_touches_the_app() {
        let dir = std::env::temp_dir().join(format!("saowei-admin-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let dir = fs::canonicalize(&dir).unwrap();
        assert_ne!(fs::metadata(&dir).unwrap().uid(), 0);
        let app = dir.join("It's $(x).app");
        fs::create_dir_all(app.join("Contents")).unwrap();
        fs::write(app.join("Contents/a"), "x").unwrap();
        fs::write(dir.join("outside"), "x").unwrap();
        fs::hard_link(dir.join("outside"), app.join("Contents/shared")).unwrap();
        symlink(dir.join("outside"), app.join("link")).unwrap();
        let name = "It's $(x).app";
        assert_eq!(
            touched(&app),
            [
                name.to_owned(),
                format!("{name}/Contents"),
                format!("{name}/Contents/a"),
                format!("{name}/link")
            ]
        );
        // 应用或上级目录换成了链接，一个都不改。
        symlink(&app, dir.join("Link.app")).unwrap();
        assert!(touched(&dir.join("Link.app")).is_empty());
        symlink(&dir, dir.join("up")).unwrap();
        assert!(touched(&dir.join("up").join(name)).is_empty());
        fs::remove_dir_all(&dir).unwrap();
    }
}
