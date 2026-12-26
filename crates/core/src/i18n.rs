//! 界面语言：简体中文和英文。默认跟随系统，可以在扫尾里手动选，也可以用 SAOWEI_LANG=zh 或 en 临时指定。

use serde::Serialize;
use std::cell::Cell;
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};

static ENGLISH: AtomicBool = AtomicBool::new(false);

thread_local! {
    /// 只在 `both` 里用：临时换一种语言，不影响别的线程。
    static FORCED: Cell<Option<bool>> = const { Cell::new(None) };
}

pub fn english() -> bool {
    FORCED.get().unwrap_or_else(|| ENGLISH.load(Ordering::Relaxed))
}

/// 两种语言各存一份的句子。换语言时直接换着显示，不用重新扫描。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Words {
    pub zh: String,
    pub en: String,
}

impl Words {
    pub fn now(&self) -> &str {
        pick(&self.zh, &self.en)
    }
}

/// 把同一句话用两种语言各写一遍。
pub fn both(write: impl Fn() -> String) -> Words {
    let old = FORCED.replace(Some(false));
    let zh = write();
    FORCED.set(Some(true));
    let en = write();
    FORCED.set(old);
    Words { zh, en }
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
    saved("lang")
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
    save("lang", lang)?;
    init();
    Ok(())
}

/// 外观：system（跟随系统）、light（浅色）或 dark（深色）。
pub fn look() -> String {
    saved("look")
        .filter(|l| l == "light" || l == "dark")
        .unwrap_or_else(|| "system".to_owned())
}

pub fn set_look(look: &str) -> Result<(), String> {
    if !["system", "light", "dark"].contains(&look) {
        return Err(crate::tr!(
            "外观只能是 system、light 或 dark",
            "The appearance must be system, light or dark"
        ));
    }
    save("look", look)
}

fn all_saved() -> serde_json::Map<String, serde_json::Value> {
    settings()
        .and_then(|p| fs::read(p).ok())
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

pub(crate) fn saved(name: &str) -> Option<String> {
    all_saved().get(name)?.as_str().map(str::to_owned)
}

/// 只改一项，别的设置留着。
pub(crate) fn save(name: &str, value: &str) -> Result<(), String> {
    let path = settings().ok_or_else(|| crate::tr!("找不到用户目录", "Can't find your home folder"))?;
    let mut all = all_saved();
    all.insert(name.to_owned(), value.into());
    fs::create_dir_all(path.parent().unwrap_or(&path))
        .and_then(|()| fs::write(&path, serde_json::Value::from(all).to_string()))
        .map_err(|e| crate::tr!("设置没存成：{e}", "Couldn't save the setting: {e}"))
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

/// 和 `tr!` 一样，但两种语言都写好：返回 `Words`。
#[macro_export]
macro_rules! words {
    ($($t:tt)*) => { $crate::i18n::both(|| $crate::tr!($($t)*)) };
}
