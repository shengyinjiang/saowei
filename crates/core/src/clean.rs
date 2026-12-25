//! 清理：动手前把每一项重新检查一遍，任何一条不满足就跳过。

use crate::env::{self, Env};
use crate::inuse::InUse;
use crate::log::{self, Action, Record};
use crate::rules::{Kind, Rule};
use crate::scan::{self, Item, Report};
use crate::{fsx, keep, quarantine, rescue, safety, workspace, worktree};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", content = "text", rename_all = "snake_case")]
pub enum Outcome {
    /// 已经删除，空间腾出来了。
    Deleted,
    /// 在暂存区放 3 天，到期自动删除。
    Stashed,
    /// 在暂存区一直留着，直到你清空。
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
    pub deleted: u64,
    pub stashed: u64,
    pub quarantined: u64,
    pub rescued: usize,
    pub archive: Option<PathBuf>,
    pub free_before: u64,
    pub free_after: u64,
}

/// 清到哪了，边清边告诉界面。
#[derive(Debug, Clone, Serialize)]
pub struct Progress {
    pub done: usize,
    pub total: usize,
    /// 已经清掉的大小。
    pub cleaned: u64,
    /// 0 到 1。按项数和大小各算一半：小文件多时在动，大文件也占得上份量。
    pub part: f64,
    /// 正在清的这一项。全部做完时是空的。
    pub shown: String,
}

pub struct Options {
    /// 先把成果复制到存档目录。
    pub rescue: bool,
    /// "放心清"的内容不留 3 天，立刻删除。
    pub now: bool,
    /// 由定时任务触发。
    pub auto: bool,
}

pub fn run(env: &Env, report: &Report, ids: &[String], opts: &Options) -> Summary {
    run_with(env, report, ids, opts, &InUse::snapshot())
}

/// 边清边报进度。每清一项之前报一次，全部做完再报一次。
pub fn run_watched(
    env: &Env,
    report: &Report,
    ids: &[String],
    opts: &Options,
    watch: &mut dyn FnMut(Progress),
) -> Summary {
    run_all(env, report, ids, opts, &InUse::snapshot(), watch)
}

pub fn run_with(env: &Env, report: &Report, ids: &[String], opts: &Options, inuse: &InUse) -> Summary {
    run_all(env, report, ids, opts, inuse, &mut |_| {})
}

pub fn run_all(
    env: &Env,
    report: &Report,
    ids: &[String],
    opts: &Options,
    inuse: &InUse,
    watch: &mut dyn FnMut(Progress),
) -> Summary {
    let free = || env::disk_space(&env.home).map_or(0, |d| d.0);
    let mut sum = Summary {
        free_before: free(),
        ..Summary::default()
    };
    let archive = env.archive_dir.join(env::local_stamp(env.now));
    let mut projects: HashMap<&PathBuf, bool> = HashMap::new();
    let ids: HashSet<&String> = ids.iter().collect();
    let list: Vec<&Item> = report.items.iter().filter(|i| ids.contains(&i.id)).collect();
    let all: u64 = list.iter().map(|i| i.bytes).sum();
    let mut seen = 0;
    let progress = |done: usize, seen: u64, sum: &Summary, shown: &str| {
        let share = |a: f64, b: f64| if b > 0.0 { a / b } else { 1.0 };
        Progress {
            done,
            total: list.len(),
            cleaned: sum.deleted + sum.stashed + sum.quarantined,
            part: (share(done as f64, list.len() as f64) + share(seen as f64, all as f64)) / 2.0,
            shown: shown.to_owned(),
        }
    };
    for (n, item) in list.iter().copied().enumerate() {
        watch(progress(n, seen, &sum, &item.shown));
        seen += item.bytes;
        let rule = report.rule_of(item);
        // 用户明知项目在用还选了它，项目有改动是正常的。
        let active = item.status == scan::Status::Active;
        let changed = !active
            && item.project.as_ref().is_some_and(|p| {
                *projects
                    .entry(p)
                    .or_insert_with(|| workspace::changed_since(p, report.started))
            });
        let ready = if changed {
            Err(crate::tr!(
                "所在的项目在扫描之后又有改动",
                "Its project changed since the scan"
            ))
        } else {
            recheck(env, rule, item, inuse, opts.auto)
        };
        let outcome = match ready {
            Err(why) => Outcome::Skipped(why),
            Ok(()) => match clean_one(env, rule, item, opts, &archive, &mut sum) {
                Ok(o) => o,
                Err(e) => Outcome::Failed(e),
            },
        };
        match outcome {
            Outcome::Deleted => sum.deleted += item.reclaim,
            Outcome::Stashed => sum.stashed += item.reclaim,
            Outcome::Quarantined => sum.quarantined += item.reclaim,
            _ => {}
        }
        sum.lines.push(Line {
            id: item.id.clone(),
            shown: item.shown.clone(),
            bytes: item.bytes,
            outcome,
        });
    }
    watch(progress(list.len(), seen, &sum, ""));
    sum.free_after = free();
    sum
}

fn recheck(env: &Env, rule: &Rule, item: &Item, inuse: &InUse, auto: bool) -> Result<(), String> {
    let active = item.status == scan::Status::Active;
    if !item.status.cleanable() || (auto && active) {
        return Err(item.status.label());
    }
    // 名单可能在扫描之后改过，重新读一遍。
    let list = keep::load(env);
    if list.broken {
        return Err(keep::broken_text());
    }
    if item.all_paths().any(|p| list.covers(p)) {
        return Err(scan::Status::Kept.label());
    }
    if let Some(app) = rule.quit.iter().find(|a| inuse.app_running(a)) {
        return Err(crate::tr!("{} 开着", "{} is open", app.trim_end_matches(".app")));
    }
    let mut newest = 0;
    for p in item.all_paths() {
        safety::check(env, rule, p)?;
        if inuse.uses(p) {
            return Err(crate::tr!("有程序在用", "In use by a program"));
        }
        newest = newest.max(fsx::measure(p).newest);
    }
    if active {
        return Ok(());
    }
    if newest > item.newest || scan::is_recent(env, rule, newest) {
        return Err(crate::tr!("扫描之后又有改动", "Changed since the scan"));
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
        let to = log::ready(env)?;
        let biggest = log::biggest(&item.path);
        worktree::remove(&item.path)?;
        log::write(
            &to,
            &Record {
                at: env.now,
                action: Action::WorktreeRemoved,
                auto: opts.auto,
                rule: rule.id.clone(),
                name: rule.title().to_owned(),
                from: vec![item.path.clone()],
                bytes: item.bytes,
                files: item.files,
                biggest,
            },
        )?;
        return Ok(Outcome::Deleted);
    }
    if opts.rescue
        && let Some(o) = &item.outcomes
    {
        let name = item.path.file_name().unwrap_or_default();
        let dest = archive.join(rule.title()).join(name);
        sum.rescued += rescue::save(&item.path, &o.files, &dest)?;
        sum.archive = Some(archive.to_path_buf());
    }
    let id = quarantine::put(env, item, rule.title(), opts.auto)?;
    if item.quarantine {
        return Ok(Outcome::Quarantined);
    }
    if opts.now {
        quarantine::purge(env, &id)?;
        return Ok(Outcome::Deleted);
    }
    Ok(Outcome::Stashed)
}
