//! 暂存区：可能还有用的东西先挪到这里，后悔了可以放回原处。

use crate::env::Env;
use crate::scan::Item;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entry {
    pub id: String,
    pub rule: String,
    pub name: String,
    pub at: i64,
    pub bytes: u64,
    /// 原来的位置，顺序和存放的编号一致。
    pub from: Vec<PathBuf>,
}

fn root(env: &Env) -> PathBuf {
    env.data_dir.join("暂存区")
}

pub fn list(env: &Env) -> Vec<Entry> {
    let mut all: Vec<Entry> = fs::read_dir(root(env))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| fs::read(e.path().join("info.json")).ok())
        .filter_map(|b| serde_json::from_slice(&b).ok())
        .collect();
    all.sort_by(|a: &Entry, b: &Entry| b.at.cmp(&a.at).then(b.bytes.cmp(&a.bytes)));
    all
}

pub fn put(env: &Env, item: &Item, rule_name: &str) -> Result<(), String> {
    let id = format!("{}-{}", env.now, item.id);
    let dir = root(env).join(&id);
    let from: Vec<PathBuf> = item.all_paths().cloned().collect();
    let entry =
        Entry { id, rule: item.rule.clone(), name: rule_name.to_owned(), at: env.now, bytes: item.bytes, from };
    fs::create_dir_all(&dir).map_err(|e| format!("建不了暂存目录：{e}"))?;
    // 先写说明再挪，中途断电也知道东西原来在哪。
    let info = serde_json::to_vec_pretty(&entry).map_err(|e| e.to_string())?;
    fs::write(dir.join("info.json"), info).map_err(|e| format!("写不了暂存说明：{e}"))?;
    for (i, src) in entry.from.iter().enumerate() {
        if let Err(e) = fs::rename(src, dir.join(i.to_string())) {
            for (j, done) in entry.from.iter().enumerate().take(i) {
                let _ = fs::rename(dir.join(j.to_string()), done);
            }
            // 只有东西都放回去了，才删掉暂存目录。
            let empty = (0..entry.from.len()).all(|j| fs::symlink_metadata(dir.join(j.to_string())).is_err());
            if empty {
                let _ = fs::remove_dir_all(&dir);
            }
            return Err(format!("移不过去：{e}"));
        }
    }
    Ok(())
}

fn find(env: &Env, id: &str) -> Result<(PathBuf, Entry), String> {
    let entry = list(env).into_iter().find(|e| e.id == id).ok_or("暂存区里没有这一项")?;
    Ok((root(env).join(&entry.id), entry))
}

pub fn restore(env: &Env, id: &str) -> Result<Vec<PathBuf>, String> {
    let (dir, entry) = find(env, id)?;
    let stored = |i: usize| dir.join(i.to_string());
    for (i, to) in entry.from.iter().enumerate() {
        if exists(&stored(i)) && exists(to) {
            return Err(format!("原来的位置已经有新内容：{}", env.display(to)));
        }
    }
    for (i, to) in entry.from.iter().enumerate() {
        if exists(&stored(i)) {
            let parent = to.parent().ok_or("原来的位置不正确")?;
            fs::create_dir_all(parent)
                .and_then(|()| fs::rename(stored(i), to))
                .map_err(|e| format!("放不回去：{e}"))?;
        }
    }
    fs::remove_dir_all(&dir).map_err(|e| format!("已放回，但暂存说明没删掉：{e}"))?;
    Ok(entry.from)
}

/// 彻底删除一项，返回它的大小。
pub fn purge(env: &Env, id: &str) -> Result<u64, String> {
    let (dir, entry) = find(env, id)?;
    fs::remove_dir_all(&dir).map_err(|e| format!("没删干净：{e}"))?;
    Ok(entry.bytes)
}

fn exists(p: &Path) -> bool {
    fs::symlink_metadata(p).is_ok()
}
