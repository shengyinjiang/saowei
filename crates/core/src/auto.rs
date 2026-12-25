//! 每天自动清理：只处理"放心清"，先进暂存区放 3 天。用系统的定时任务运行，不用开着扫尾。

use crate::clean::{self, Options, Summary};
use crate::env::Env;
use crate::log::{self, Action};
use crate::rules::RuleSet;
use crate::{history, quarantine, scan};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// 一次超过这么多就不自动动手，先让你看一眼。
const LIMIT: u64 = 20 << 30;
const HOUR: u32 = 12;
const MINUTE: u32 = 30;

#[derive(Debug)]
pub enum Outcome {
    Done {
        summary: Box<Summary>,
        expired: u64,
    },
    TooMuch(u64),
    /// 没查到哪些文件正在用，这次跳过。
    Unknown,
}

pub fn run(env: &Env, set: &RuleSet) -> Result<Outcome, String> {
    let _lock = lock(env)?;
    let (expired, _) = quarantine::purge_expired(env);
    let report = scan::run(env, set);
    let _ = history::append(env, &history::snapshot(&report));
    if report.inuse_unknown {
        return Ok(Outcome::Unknown);
    }
    let picked: Vec<_> = report.items.iter().filter(|i| i.preselect).collect();
    let total: u64 = picked.iter().map(|i| i.reclaim).sum();
    if total > LIMIT {
        return Ok(Outcome::TooMuch(total));
    }
    let ids: Vec<String> = picked.iter().map(|i| i.id.clone()).collect();
    let opts = Options {
        rescue: false,
        now: false,
        auto: true,
    };
    Ok(Outcome::Done {
        summary: Box::new(clean::run(env, &report, &ids, &opts)),
        expired,
    })
}

/// 同一时间只允许一个扫尾动文件。返回的文件关闭时自动解锁。
pub fn lock(env: &Env) -> Result<fs::File, String> {
    fs::create_dir_all(&env.data_dir)
        .map_err(|e| crate::tr!("建不了数据目录：{e}", "Can't create the data folder: {e}"))?;
    let f = fs::File::create(env.data_dir.join("运行中.lock"))
        .map_err(|e| crate::tr!("锁文件打不开：{e}", "Can't open the lock file: {e}"))?;
    // 刚放开的锁，可能被同一刻启动的子进程多占一瞬间，所以多试几次。
    for _ in 0..20 {
        if f.try_lock().is_ok() {
            return Ok(f);
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    Err(crate::tr!(
        "扫尾正在另一处清理，等它做完再试",
        "Saowei is cleaning somewhere else. Try again when it finishes."
    ))
}

/// 手动清过一次，才能打开自动清理。
pub fn allowed(env: &Env) -> bool {
    log::load(env)
        .iter()
        .any(|r| !r.auto && matches!(r.action, Action::Stashed | Action::Deleted))
}

fn label() -> &'static str {
    if is_demo() {
        "app.saowei.mac.auto.demo"
    } else {
        "app.saowei.mac.auto"
    }
}

fn is_demo() -> bool {
    std::env::var_os("SAOWEI_ROOT").is_some()
}

fn plist_path(env: &Env) -> PathBuf {
    env.home.join("Library/LaunchAgents").join(format!("{}.plist", label()))
}

/// 用户有没有在扫尾里打开过自动清理。
pub fn turned_on(env: &Env) -> bool {
    plist_path(env).is_file()
}

/// 是否已经打开，并且指向现在这个程序。应用挪过位置后要重新打开。
pub fn enabled(env: &Env, program: &Path) -> bool {
    fs::read_to_string(plist_path(env)).is_ok_and(|t| t.contains(&format!("<string>{}</string>", xml(program))))
}

pub fn enable(env: &Env, program: &Path) -> Result<(), String> {
    if !allowed(env) {
        return Err(crate::tr!(
            "请先手动清理一次，确认没有误删，再打开自动清理",
            "Clean once by hand first and check nothing was removed by mistake. Then you can turn on daily cleaning."
        ));
    }
    if !program.is_file() {
        return Err(crate::tr!(
            "找不到命令行程序，请用打包好的扫尾打开",
            "Can't find the command-line tool. Open the packaged Saowei app instead."
        ));
    }
    let path = plist_path(env);
    let _ = launchctl(&["bootout", &format!("{}/{}", domain(), label())]);
    fs::create_dir_all(path.parent().unwrap_or(&env.home))
        .and_then(|()| fs::write(&path, plist(program)))
        .map_err(|e| crate::tr!("定时任务没写成：{e}", "Couldn't save the schedule: {e}"))?;
    launchctl(&["bootstrap", &domain(), &path.to_string_lossy()]).inspect_err(|_| {
        let _ = fs::remove_file(&path);
    })
}

pub fn disable(env: &Env) -> Result<(), String> {
    let _ = launchctl(&["bootout", &format!("{}/{}", domain(), label())]);
    match fs::remove_file(plist_path(env)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            Err(crate::tr!("定时任务没删掉：{e}", "Couldn't remove the schedule: {e}"))
        }
        _ => Ok(()),
    }
}

fn domain() -> String {
    format!("gui/{}", crate::env::uid())
}

fn launchctl(args: &[&str]) -> Result<(), String> {
    let out = Command::new("/bin/launchctl")
        .args(args)
        .output()
        .map_err(|e| crate::tr!("launchctl 没运行起来：{e}", "Couldn't run launchctl: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(crate::tr!(
            "系统没有接受定时任务：{}",
            "macOS rejected the schedule: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ))
    }
}

fn xml(p: &Path) -> String {
    p.to_string_lossy()
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn plist(program: &Path) -> String {
    // 演示时把演示目录一起带过去，定时任务才不会去动真实文件。
    let vars: String = ["SAOWEI_ROOT", "SAOWEI_DAYS"]
        .iter()
        .filter_map(|k| {
            Some(format!(
                "<key>{k}</key><string>{}</string>",
                xml(Path::new(&std::env::var_os(k)?))
            ))
        })
        .collect();
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>Label</key><string>{}</string>
  <key>ProgramArguments</key><array><string>{}</string><string>auto</string></array>
  <key>EnvironmentVariables</key><dict>{vars}</dict>
  <key>StartCalendarInterval</key><dict><key>Hour</key><integer>{HOUR}</integer><key>Minute</key><integer>{MINUTE}</integer></dict>
  <key>ProcessType</key><string>Background</string>
  <key>LowPriorityIO</key><true/>
  <key>AssociatedBundleIdentifiers</key><string>app.saowei.mac</string>
</dict></plist>
"#,
        label(),
        xml(program)
    )
}

/// 清完发一条系统通知。
pub fn notify(text: &str) {
    if is_demo() {
        return;
    }
    // 文字作为参数传进去，不拼进脚本。
    let script = "on run argv\ndisplay notification (item 1 of argv) with title (item 2 of argv)\nend run";
    let title = crate::i18n::pick("扫尾", "Saowei");
    let _ = Command::new("/usr/bin/osascript")
        .args(["-e", script, text, title])
        .status();
}
