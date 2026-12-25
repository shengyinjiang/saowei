//! 清理记录：哪天动了什么、原来在哪、多大。只追加，不改写。

use crate::env::Env;
use crate::fsx;
use crate::i18n::pick;
use serde::{Deserialize, Serialize};
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    /// 移到暂存区。
    Stashed,
    /// 放回原处。
    Restored,
    /// 手动彻底删除。
    Deleted,
    /// 暂存到期，自动删除。
    Expired,
    /// 移除 Git 工作树，分支还在。
    WorktreeRemoved,
}

impl Action {
    pub fn label(self) -> &'static str {
        match self {
            Action::Stashed => pick("移到暂存区", "Moved to holding"),
            Action::Restored => pick("放回原处", "Put back"),
            Action::Deleted => pick("彻底删除", "Deleted for good"),
            Action::Expired => pick("到期删除", "Expired and deleted"),
            Action::WorktreeRemoved => pick("移除工作树", "Worktree removed"),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Record {
    pub at: i64,
    pub action: Action,
    /// 是自动清理做的，还是你手动点的。
    pub auto: bool,
    /// 规则编号。显示时用它查当前语言的名称。
    #[serde(default)]
    pub rule: String,
    pub name: String,
    pub from: Vec<PathBuf>,
    pub bytes: u64,
    pub files: u64,
    /// 里面最大的几个文件，方便日后认出这是什么。
    pub biggest: Vec<String>,
}

fn open(env: &Env) -> Result<File, String> {
    fs::create_dir_all(&env.data_dir)
        .and_then(|()| {
            OpenOptions::new()
                .create(true)
                .append(true)
                .open(env.data_dir.join("清理记录.jsonl"))
        })
        .map_err(|e| {
            crate::tr!(
                "写不了清理记录，所以没有动它：{e}",
                "Can't write the cleaning log, so nothing was touched: {e}"
            )
        })
}

/// 动手前先确认记录写得进去。记不下来就不删。
pub fn ready(env: &Env) -> Result<File, String> {
    open(env)
}

pub fn write(mut to: &File, record: &Record) -> Result<(), String> {
    let line = serde_json::to_string(record).map_err(|e| e.to_string())? + "\n";
    to.write_all(line.as_bytes())
        .map_err(|e| crate::tr!("清理记录没写成：{e}", "Couldn't write the cleaning log: {e}"))
}

/// 从新到旧。
pub fn load(env: &Env) -> Vec<Record> {
    let text = fs::read_to_string(env.data_dir.join("清理记录.jsonl")).unwrap_or_default();
    let mut all: Vec<Record> = text.lines().filter_map(|l| serde_json::from_str(l).ok()).collect();
    all.reverse();
    all
}

pub fn biggest(root: &Path) -> Vec<String> {
    let mut files: Vec<(u64, String)> = Vec::new();
    fsx::walk(root, &mut |p, m| {
        if m.is_file() {
            let rel = p
                .strip_prefix(root)
                .ok()
                .filter(|r| !r.as_os_str().is_empty())
                .unwrap_or(p);
            files.push((m.len(), rel.display().to_string()));
        }
    });
    files.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    files.into_iter().take(5).map(|(_, n)| n).collect()
}
