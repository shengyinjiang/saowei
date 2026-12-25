//! 界面语言：简体中文和英文。跟随系统语言，可以用 SAOWEI_LANG=zh 或 en 指定。

use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};

static ENGLISH: AtomicBool = AtomicBool::new(false);

pub fn english() -> bool {
    ENGLISH.load(Ordering::Relaxed)
}

pub fn set_english(on: bool) {
    ENGLISH.store(on, Ordering::Relaxed);
}

/// 程序启动时调用一次。
pub fn init() {
    let lang = std::env::var("SAOWEI_LANG").ok().or_else(|| {
        // 系统设置里语言列表的第一项，形如 "zh-Hans-CN"。
        let out = Command::new("/usr/bin/defaults").args(["read", "-g", "AppleLanguages"]).output().ok()?;
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        text.split('"').nth(1).map(str::to_owned)
    });
    set_english(lang.is_some_and(|l| !l.to_lowercase().starts_with("zh")));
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
