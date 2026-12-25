//! 界面语言：简体中文和英文。默认跟随系统，可以在扫尾里手动选，也可以用 SAOWEI_LANG=zh 或 en 临时指定。

use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};

static ENGLISH: AtomicBool = AtomicBool::new(false);

pub fn english() -> bool {
    ENGLISH.load(Ordering::Relaxed)
}

pub fn set_english(on: bool) {
    ENGLISH.store(on, Ordering::Relaxed);
}

/// 定下用哪种语言。先看 SAOWEI_LANG，再看你在扫尾里选的，都没有就跟随系统。
/// 程序启动时调用一次，改了设置后再调用一次。
pub fn init() {
    let lang = std::env::var("SAOWEI_LANG")
        .ok()
        .or_else(|| Some(choice()).filter(|c| c != "system"))
        .or_else(system);
    set_english(lang.is_some_and(|l| !l.to_lowercase().starts_with("zh")));
}

/// 系统设置里语言列表的第一项，形如 "zh-Hans-CN"。
fn system() -> Option<String> {
    let out = Command::new("/usr/bin/defaults")
        .args(["read", "-g", "AppleLanguages"])
        .output()
        .ok()?;
    String::from_utf8_lossy(&out.stdout)
        .split('"')
        .nth(1)
        .map(str::to_owned)
}

fn settings() -> Option<PathBuf> {
    Some(crate::env::data_dir()?.join("设置.json"))
}

/// 你选的语言：system（跟随系统）、zh 或 en。
pub fn choice() -> String {
    settings()
        .and_then(|p| fs::read(p).ok())
        .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
        .and_then(|v| v["lang"].as_str().map(str::to_owned))
        .filter(|l| l == "zh" || l == "en")
        .unwrap_or_else(|| "system".to_owned())
}

/// 记住选的语言，并立刻生效。
pub fn set_choice(lang: &str) -> Result<(), String> {
    if !["system", "zh", "en"].contains(&lang) {
        return Err(crate::tr!(
            "语言只能是 system、zh 或 en",
            "The language must be system, zh or en"
        ));
    }
    let path = settings().ok_or_else(|| crate::tr!("找不到用户目录", "Can't find your home folder"))?;
    fs::create_dir_all(path.parent().unwrap_or(&path))
        .and_then(|()| fs::write(&path, serde_json::json!({ "lang": lang }).to_string()))
        .map_err(|e| crate::tr!("设置没存成：{e}", "Couldn't save the setting: {e}"))?;
    init();
    Ok(())
}

/// 两种语言里选一个。
pub fn pick<'a>(zh: &'a str, en: &'a str) -> &'a str {
    if english() { en } else { zh }
}

/// 带参数的句子：`tr!("已放回 {} 项", "Put back {} items", n)`。
#[macro_export]
macro_rules! tr {
    ($zh:literal, $en:literal $(, $arg:expr)* $(,)?) => {
        if $crate::i18n::english() { format!($en $(, $arg)*) } else { format!($zh $(, $arg)*) }
    };
}
