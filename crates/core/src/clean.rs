//! 清理：动手前把每一项重新检查一遍，任何一条不满足就跳过。

use crate::env::{self, Env};
use crate::inuse::InUse;
use crate::rules::{Kind, Rule};
use crate::scan::{self, Item, Report};
use crate::{fsx, quarantine, rescue, safety, worktree};
use serde::Serialize;
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", content = "text", rename_all = "snake_case")]
pub enum Outcome {
    Deleted,
    Quarantined,
    Skipped(String),
    Failed(String),
}

#[derive(Debug, Clone, Serialize)]
pub struct Line {
    pub id: String,
    pub shown: String,
    pub bytes: u64,
    pub outcome: Outcome,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Summary {
    pub lines: Vec<Line>,
    /// 直接删除的大小。
    pub deleted: u64,
    /// 移到暂存区的大小，清空暂存区后才腾出空间。
    pub quarantined: u64,
    pub rescued: usize,
    pub archive: Option<PathBuf>,
    pub free_before: u64,
    pub free_after: u64,
}

pub struct Options {
    /// 先把成果复制到存档目录。
    pub rescue: bool,
}

pub fn run(env: &Env, report: &Report, ids: &[String], opts: &Options) -> Summary {
    run_with(env, report, ids, opts, &InUse::snapshot())
}

pub fn run_with(env: &Env, report: &Report, ids: &[String], opts: &Options, inuse: &InUse) -> Summary {
    let free = || env::disk_space(&env.home).map_or(0, |d| d.0);
    let mut sum = Summary { free_before: free(), ..Summary::default() };
    let archive = env.archive_dir.join(env::local_stamp(env.now));
    for item in report.items.iter().filter(|i| ids.contains(&i.id)) {
        let rule = report.rule_of(item);
        let outcome = match recheck(env, rule, item, inuse) {
            Err(why) => Outcome::Skipped(why),
            Ok(()) => match clean_one(env, rule, item, opts, &archive, &mut sum) {
                Ok(o) => o,
                Err(e) => Outcome::Failed(e),
            },
        };
        match outcome {
            Outcome::Deleted => sum.deleted += item.reclaim,
            Outcome::Quarantined => sum.quarantined += item.reclaim,
            _ => {}
        }
        sum.lines.push(Line { id: item.id.clone(), shown: item.shown.clone(), bytes: item.bytes, outcome });
    }
    sum.free_after = free();
    sum
}

fn recheck(env: &Env, rule: &Rule, item: &Item, inuse: &InUse) -> Result<(), String> {
    if !item.status.cleanable() {
        return Err(item.status.label());
    }
    if let Some(app) = rule.quit.iter().find(|a| inuse.app_running(a)) {
        return Err(format!("{} 开着", app.trim_end_matches(".app")));
    }
    let mut newest = 0;
    for p in item.all_paths() {
        safety::check(env, rule, p)?;
        if inuse.uses(p) {
            return Err("有程序在用".into());
        }
        newest = newest.max(fsx::measure(p).newest);
    }
    if newest > item.newest || scan::is_recent(env, rule, newest) {
        return Err("扫描之后又有改动".into());
    }
    Ok(())
}

fn clean_one(
    env: &Env,
    rule: &Rule,
    item: &Item,
    opts: &Options,
    archive: &std::path::Path,
    sum: &mut Summary,
) -> Result<Outcome, String> {
    if rule.kind == Kind::Worktree {
        return worktree::remove(&item.path).map(|()| Outcome::Deleted);
    }
    if opts.rescue
        && let Some(o) = &item.outcomes
    {
        let name = item.path.file_name().unwrap_or_default();
        let dest = archive.join(&rule.name).join(name);
        sum.rescued += rescue::save(&item.path, &o.files, &dest)?;
        sum.archive = Some(archive.to_path_buf());
    }
    if item.quarantine {
        return quarantine::put(env, item, &rule.name).map(|()| Outcome::Quarantined);
    }
    for p in item.all_paths() {
        delete(env, p)?;
    }
    Ok(Outcome::Deleted)
}

/// 先改名挪走再删，程序不会看到删了一半的目录。
fn delete(env: &Env, path: &std::path::Path) -> Result<(), String> {
    let staging = env.data_dir.join("删除中");
    fs::create_dir_all(&staging).map_err(|e| format!("建不了工作目录：{e}"))?;
    let mut target = path.to_path_buf();
    let moved = staging.join(format!("{}-{}", std::process::id(), item_seq()));
    if fs::rename(path, &moved).is_ok() {
        target = moved;
    }
    let meta = fs::symlink_metadata(&target).map_err(|e| e.to_string())?;
    // remove_dir_all 不跟随符号链接，只会删掉链接本身。
    let r = if meta.is_dir() { fs::remove_dir_all(&target) } else { fs::remove_file(&target) };
    r.map_err(|e| format!("没删干净：{e}（剩余内容在 {}）", target.display()))
}

fn item_seq() -> usize {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static SEQ: AtomicUsize = AtomicUsize::new(0);
    SEQ.fetch_add(1, Ordering::Relaxed)
}
