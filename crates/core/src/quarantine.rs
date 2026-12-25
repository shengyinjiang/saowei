//! 暂存区：清理时不直接删除，先挪到这里，后悔了可以放回原处。
//! "放心清"的内容放满 3 天自动删除；"要你看"的一直留着，直到你自己清空。

use crate::env::Env;
use crate::log::{self, Action, Record};
use crate::scan::Item;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

pub const KEEP_DAYS: i64 = 3;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entry {
    pub id: String,
    pub rule: String,
    pub name: String,
    pub at: i64,
    /// 到期时间。没有就一直留着。
    #[serde(default)]
    pub expires: Option<i64>,
    pub bytes: u64,
    #[serde(default)]
    pub files: u64,
    #[serde(default)]
    pub biggest: Vec<String>,
    /// 原来的位置，顺序和存放的编号一致。
    pub from: Vec<PathBuf>,
}

impl Entry {
    fn record(&self, env: &Env, action: Action, auto: bool) -> Record {
        Record {
            at: env.now,
            action,
            auto,
            rule: self.rule.clone(),
            name: self.name.clone(),
            from: self.from.clone(),
            bytes: self.bytes,
            files: self.files,
            biggest: self.biggest.clone(),
        }
    }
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

/// 挪进暂存区，返回编号。
pub fn put(env: &Env, item: &Item, rule_name: &str, auto: bool) -> Result<String, String> {
    let log = log::ready(env)?;
    let id = format!("{}-{}", env.now, item.id);
    let dir = root(env).join(&id);
    let entry = Entry {
        id: id.clone(),
        rule: item.rule.clone(),
        name: rule_name.to_owned(),
        at: env.now,
        expires: (!item.quarantine).then_some(env.now + KEEP_DAYS * 86400),
        bytes: item.bytes,
        files: item.files,
        biggest: log::biggest(&item.path),
        from: item.all_paths().cloned().collect(),
    };
    fs::create_dir_all(&dir).map_err(|e| crate::tr!("建不了暂存目录：{e}", "Can't create the holding folder: {e}"))?;
    // 先写说明再挪，中途断电也知道东西原来在哪。
    let info = serde_json::to_vec_pretty(&entry).map_err(|e| e.to_string())?;
    fs::write(dir.join("info.json"), info)
        .map_err(|e| crate::tr!("写不了暂存说明：{e}", "Can't write the holding note: {e}"))?;
    for (i, src) in entry.from.iter().enumerate() {
        if let Err(e) = fs::rename(src, dir.join(i.to_string())) {
            for (j, done) in entry.from.iter().enumerate().take(i) {
                let _ = fs::rename(dir.join(j.to_string()), done);
            }
            // 只有东西都放回去了，才删掉暂存目录。
            if (0..entry.from.len()).all(|j| !exists(&dir.join(j.to_string()))) {
                let _ = fs::remove_dir_all(&dir);
            }
            return Err(crate::tr!("移不过去：{e}", "Couldn't move it: {e}"));
        }
    }
    log::write(&log, &entry.record(env, Action::Stashed, auto))?;
    Ok(id)
}

fn find(env: &Env, id: &str) -> Result<(PathBuf, Entry), String> {
    let entry = list(env)
        .into_iter()
        .find(|e| e.id == id)
        .ok_or(crate::tr!("暂存区里没有这一项", "That item isn't in the holding area"))?;
    Ok((root(env).join(&entry.id), entry))
}

pub fn restore(env: &Env, id: &str) -> Result<Vec<PathBuf>, String> {
    let (dir, entry) = find(env, id)?;
    let log = log::ready(env)?;
    let stored = |i: usize| dir.join(i.to_string());
    for (i, to) in entry.from.iter().enumerate() {
        if exists(&stored(i)) && exists(to) {
            return Err(crate::tr!(
                "原来的位置已经有新内容：{}",
                "Something new is already at the original place: {}",
                env.display(to)
            ));
        }
    }
    for (i, to) in entry.from.iter().enumerate() {
        if exists(&stored(i)) {
            let parent = to
                .parent()
                .ok_or(crate::tr!("原来的位置不正确", "The original place isn't valid"))?;
            fs::create_dir_all(parent)
                .and_then(|()| fs::rename(stored(i), to))
                .map_err(|e| crate::tr!("放不回去：{e}", "Couldn't put it back: {e}"))?;
        }
    }
    fs::remove_dir_all(&dir).map_err(|e| {
        crate::tr!(
            "已放回，但暂存说明没删掉：{e}",
            "Put back, but couldn't remove the holding note: {e}"
        )
    })?;
    log::write(&log, &entry.record(env, Action::Restored, false))?;
    Ok(entry.from)
}

/// 彻底删除一项，返回它的大小。
pub fn purge(env: &Env, id: &str) -> Result<u64, String> {
    remove(env, id, Action::Deleted, false)
}

/// 删除已经到期的内容，返回腾出的大小。没有到期时间的不动。
pub fn purge_expired(env: &Env) -> (u64, Vec<String>) {
    let mut freed = 0;
    let mut errors = Vec::new();
    for e in list(env).iter().filter(|e| e.expires.is_some_and(|t| t <= env.now)) {
        match remove(env, &e.id, Action::Expired, true) {
            Ok(n) => freed += n,
            Err(why) => errors.push(why),
        }
    }
    (freed, errors)
}

fn remove(env: &Env, id: &str, action: Action, auto: bool) -> Result<u64, String> {
    let (dir, entry) = find(env, id)?;
    let log = log::ready(env)?;
    // 说明文件最后删。中途失败时，剩下的内容仍然列在暂存区里。
    for i in 0..entry.from.len() {
        let p = dir.join(i.to_string());
        if exists(&p) {
            delete(&p).map_err(|e| crate::tr!("没删干净：{e}", "Couldn't delete everything: {e}"))?;
        }
    }
    fs::remove_dir_all(&dir).map_err(|e| crate::tr!("没删干净：{e}", "Couldn't delete everything: {e}"))?;
    log::write(&log, &entry.record(env, action, auto))?;
    Ok(entry.bytes)
}

fn delete(p: &Path) -> std::io::Result<()> {
    if !fs::symlink_metadata(p)?.is_dir() {
        return fs::remove_file(p);
    }
    // remove_dir_all 不跟随符号链接，只会删掉链接本身。
    fs::remove_dir_all(p).or_else(|_| {
        // 有些缓存把目录设成只读，先放开自己的写权限再删。
        use std::os::unix::fs::PermissionsExt;
        crate::fsx::walk(p, &mut |d, m| {
            if m.is_dir() {
                let _ = fs::set_permissions(d, fs::Permissions::from_mode(m.permissions().mode() | 0o700));
            }
        });
        fs::remove_dir_all(p)
    })
}

fn exists(p: &Path) -> bool {
    fs::symlink_metadata(p).is_ok()
}
