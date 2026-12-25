//! 扫描：按规则找出每一项，量大小，判断现在能不能清。只读，不改任何文件。

use crate::access::{self, Blocked};
use crate::env::Env;
use crate::fsx::{self, Usage};
use crate::i18n::{Words, both};
use crate::inuse::InUse;
use crate::keep::{self, KeepList};
use crate::rescue::{self, Outcomes};
use crate::rules::{self, Agent, Kind, Level, Rule, RuleSet};
use crate::workspace::{self, Workspace};
use crate::{safety, worktree};
use serde::Serialize;
use std::cmp::Ordering;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", content = "text", rename_all = "snake_case")]
pub enum Status {
    /// 可以清。
    Ready,
    /// 可以清，但里面有成果，要先看一眼。
    HasOutcome,
    /// 所在的项目最近还在用，但清掉能重新生成。默认不勾，用户可以自己选。
    Active,
    /// 最近改动过。
    Recent,
    /// 有程序在用。
    InUse,
    /// 要先退出某个应用。
    NeedsQuit(String),
    /// 有不能丢的内容。
    Protected(Words),
    /// 只提示。
    Keep,
    /// 你设了"以后别清"。
    Kept,
}

impl Status {
    /// 允许清，包括要用户自己选的。
    pub fn cleanable(&self) -> bool {
        self.idle() || *self == Status::Active
    }

    /// 没有在用，可以清。
    pub fn idle(&self) -> bool {
        matches!(self, Status::Ready | Status::HasOutcome)
    }

    pub fn label(&self) -> String {
        match self {
            Status::Ready => crate::tr!("可以清", "Can be cleaned"),
            Status::HasOutcome => crate::tr!("里面有成果", "Holds your work"),
            Status::Active => crate::tr!("最近用过，默认不勾", "Used recently, not checked by default"),
            Status::Recent => crate::tr!("最近还在用", "Used recently"),
            Status::InUse => crate::tr!("有程序在用", "In use by a program"),
            Status::NeedsQuit(app) => crate::tr!("退出 {app} 后可清", "Quit {app} first"),
            Status::Protected(why) => why.now().to_owned(),
            Status::Keep => crate::tr!("只提示", "Listed only"),
            Status::Kept => crate::tr!("你设了以后别清", "You chose to never clean this"),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Item {
    pub id: String,
    pub rule: String,
    pub path: PathBuf,
    /// 一起处理的同名目录。
    pub extra: Vec<PathBuf>,
    pub shown: String,
    pub bytes: u64,
    pub reclaim: u64,
    pub files: u64,
    pub newest: i64,
    pub status: Status,
    /// 不看"以后别清"时的状态，取消后用它还原。
    #[serde(skip)]
    pub own_status: Status,
    /// 所在的项目。
    #[serde(skip)]
    pub project: Option<PathBuf>,
    /// 默认是否勾选。
    pub preselect: bool,
    /// 在暂存区一直留着，不会到期自动删除。
    pub quarantine: bool,
    pub outcomes: Option<Outcomes>,
    /// 在哪个工作目录里。
    pub workspace: Option<PathBuf>,
}

impl Item {
    pub fn all_paths(&self) -> impl Iterator<Item = &PathBuf> {
        std::iter::once(&self.path).chain(&self.extra)
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Report {
    pub taken_at: i64,
    pub disk_free: u64,
    pub disk_total: u64,
    pub agents: Vec<Agent>,
    pub rules: Vec<Rule>,
    pub items: Vec<Item>,
    pub workspaces: Vec<Workspace>,
    /// 没查成哪些文件正在用，这时所有内容都不能清。
    pub inuse_unknown: bool,
    /// 没有权限、没扫到的位置。
    pub blocked: Vec<Blocked>,
    /// 设了"以后别清"的位置。
    pub kept: Vec<PathBuf>,
    /// 扫描开始的真实时间。
    #[serde(skip)]
    pub started: i64,
}

impl Report {
    pub fn total(&self, agent: &str) -> u64 {
        self.sum(|i| self.agent_of(i) == agent, |i| i.bytes)
    }

    pub fn sum(&self, keep: impl Fn(&Item) -> bool, value: impl Fn(&Item) -> u64) -> u64 {
        self.items.iter().filter(|i| keep(i)).map(value).sum()
    }

    pub fn rule_of(&self, item: &Item) -> &Rule {
        self.rules
            .iter()
            .find(|r| r.id == item.rule)
            .expect("条目的规则一定存在")
    }

    pub fn agent_of(&self, item: &Item) -> &str {
        &self.rule_of(item).agent
    }

    /// 按"以后别清"的名单更新每一项，不用重新扫描。
    pub fn apply_keep(&mut self, list: &KeepList) {
        for item in &mut self.items {
            item.status = if item.own_status != Status::Keep && item.all_paths().any(|p| list.covers(p)) {
                Status::Kept
            } else {
                item.own_status.clone()
            };
            let safe = self.rules.iter().any(|r| r.id == item.rule && r.level == Level::Safe);
            item.preselect = safe && item.status == Status::Ready;
        }
        self.kept.clone_from(&list.paths);
    }
}

pub fn run(env: &Env, set: &RuleSet) -> Report {
    // 先量大小再查占用，这样占用情况更接近扫描结束的时刻。
    let started = crate::env::unix_now();
    std::thread::scope(|s| {
        let inuse = s.spawn(InUse::snapshot);
        let blocked = s.spawn(|| access::blocked(env, set));
        let measured = collect(env, set);
        let inuse = inuse.join().unwrap_or_else(|_| InUse::from_text("", "", ""));
        let mut report = judge(env, set, measured, &inuse, started);
        report.blocked = blocked.join().unwrap_or_default();
        report
    })
}

/// 用给定的占用情况扫描，测试用。
pub fn run_with(env: &Env, set: &RuleSet, inuse: &InUse) -> Report {
    let started = crate::env::unix_now();
    let mut report = judge(env, set, collect(env, set), inuse, started);
    report.blocked = access::blocked(env, set);
    report
}

struct Found {
    rule: usize,
    path: PathBuf,
    extra: Vec<PathBuf>,
    project: Option<PathBuf>,
    usage: Usage,
    outcomes: Option<Outcomes>,
    blocker: Option<Words>,
}

/// 第几条规则、路径、同名目录，以及所在的项目和它最近一次改动。
type Job = (usize, PathBuf, Vec<PathBuf>, Option<(PathBuf, i64, Usage)>);

fn collect(env: &Env, set: &RuleSet) -> (Vec<Found>, Vec<Workspace>) {
    let rules: Vec<(usize, &Rule)> = set.rules.iter().enumerate().collect();
    let matched = fsx::together(&rules, |(_, rule)| matches(env, rule));
    let mut jobs: Vec<Job> = Vec::new();
    let mut auto = Vec::new();
    for ((i, rule), paths) in rules.iter().zip(matched) {
        for path in paths {
            if rule.auto_workspace {
                auto.push((path.clone(), rule.agent.clone()));
            }
            let twin = path.with_extension("");
            let extra = if rule.companion && twin != path && is_real_dir(&twin) {
                vec![twin]
            } else {
                Vec::new()
            };
            jobs.push((*i, path, extra, None));
        }
    }
    let look = |(i, path, extra, project): &Job| {
        let rule = &set.rules[*i];
        let mut usage = project.as_ref().map_or_else(|| fsx::measure(path), |p| p.2);
        extra.iter().for_each(|p| usage.add(fsx::measure(p)));
        if let Some((_, newest, _)) = project {
            usage.newest = usage.newest.max(*newest);
        }
        Found {
            rule: *i,
            path: path.clone(),
            extra: extra.clone(),
            project: project.as_ref().map(|p| p.0.clone()),
            usage,
            outcomes: rule.rescue.then(|| rescue::find(path)).filter(|o| o.count > 0),
            blocker: (rule.kind == Kind::Worktree).then(|| worktree::blocker(path)).flatten(),
        }
    };
    // 项目和别的内容同时扫。
    let (mut found, workspaces) = std::thread::scope(|s| {
        let others = s.spawn(|| fsx::together(&jobs, look));
        let (workspaces, left) = workspace::scan(env, set, &auto);
        let left: Vec<Job> = left
            .into_iter()
            .map(|l| (l.rule, l.path, Vec::new(), Some((l.project, l.project_newest, l.usage))))
            .collect();
        let mut found = others.join().unwrap_or_else(|e| std::panic::resume_unwind(e));
        found.extend(fsx::together(&left, look));
        (found, workspaces)
    });
    found.sort_by(|a, b| {
        a.rule
            .cmp(&b.rule)
            .then(b.usage.bytes.cmp(&a.usage.bytes))
            .then(a.path.cmp(&b.path))
    });
    (found, workspaces)
}

fn judge(
    env: &Env,
    set: &RuleSet,
    (found, workspaces): (Vec<Found>, Vec<Workspace>),
    inuse: &InUse,
    started: i64,
) -> Report {
    let (disk_free, disk_total) = crate::env::disk_space(&env.home).unwrap_or((0, 0));
    let items = found
        .into_iter()
        // 扫描期间自己消失的文件，不用再显示。
        .filter(|f| fs::symlink_metadata(&f.path).is_ok())
        .map(|f| {
            let rule = &set.rules[f.rule];
            let status = status_of(env, rule, &f, inuse);
            Item {
                id: id_of(&f.path),
                rule: rule.id.clone(),
                shown: env.display(&f.path),
                bytes: f.usage.bytes,
                reclaim: f.usage.reclaim,
                files: f.usage.files,
                newest: f.usage.newest,
                preselect: false,
                quarantine: rule.kind != Kind::Worktree && (rule.level == Level::Confirm || f.outcomes.is_some()),
                own_status: status.clone(),
                status,
                project: f.project,
                outcomes: f.outcomes,
                workspace: workspaces
                    .iter()
                    .filter(|w| f.path.starts_with(&w.path))
                    .max_by_key(|w| w.path.as_os_str().len())
                    .map(|w| w.path.clone()),
                path: f.path,
                extra: f.extra,
            }
        })
        .collect();
    let mut report = Report {
        taken_at: env.now,
        disk_free,
        disk_total,
        agents: set.agents.clone(),
        rules: set.rules.clone(),
        items,
        workspaces,
        inuse_unknown: inuse.is_unknown(),
        blocked: Vec::new(),
        kept: Vec::new(),
        started,
    };
    report.apply_keep(&keep::load(env));
    report
}

fn status_of(env: &Env, rule: &Rule, f: &Found, inuse: &InUse) -> Status {
    if rule.level == Level::Keep {
        return Status::Keep;
    }
    let all = || std::iter::once(&f.path).chain(&f.extra);
    if let Some(p) = all().find(|p| safety::check(env, rule, p).is_err()) {
        return Status::Protected(both(|| safety::check(env, rule, p).err().unwrap_or_default()));
    }
    if let Some(app) = rule.quit.iter().find(|a| inuse.app_running(a)) {
        return Status::NeedsQuit(app.trim_end_matches(".app").to_owned());
    }
    if all().any(|p| inuse.uses(p)) {
        return Status::InUse;
    }
    if f.usage.unreadable > 0 {
        return Status::Protected(crate::words!("有内容没有权限读取", "Some of it can't be read"));
    }
    if is_recent(env, rule, f.usage.newest) {
        // 依赖、缓存这类能重新生成，磁盘不够时让用户自己决定。
        return if rule.kind == Kind::Workspace {
            Status::Active
        } else {
            Status::Recent
        };
    }
    if let Some(why) = &f.blocker {
        return Status::Protected(why.clone());
    }
    if f.outcomes.is_some() {
        Status::HasOutcome
    } else {
        Status::Ready
    }
}

pub fn is_recent(env: &Env, rule: &Rule, newest: i64) -> bool {
    env.now - newest < rule.idle_hours * 3600
}

pub(crate) fn id_of(path: &Path) -> String {
    use std::os::unix::ffi::OsStrExt;
    let h = path
        .as_os_str()
        .as_bytes()
        .iter()
        .fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
            (h ^ u64::from(*b)).wrapping_mul(0x100_0000_01b3)
        });
    format!("{h:016x}")
}

fn is_real_dir(p: &Path) -> bool {
    fs::symlink_metadata(p).is_ok_and(|m| m.is_dir())
}

/// `base` 下面符合通配写法、而且真的存在的路径。
pub fn expand(base: &Path, patterns: &[String]) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for pattern in patterns {
        let mut level = vec![base.to_path_buf()];
        for segment in pattern.split('/') {
            level = level.iter().flat_map(|dir| children(dir, segment)).collect();
        }
        found.extend(level);
    }
    found
}

/// 规则匹配到的路径。版本类规则会先去掉要保留的版本。
pub fn matches(env: &Env, rule: &Rule) -> Vec<PathBuf> {
    match rule.kind {
        Kind::Worktree => return worktree::discover(env),
        Kind::Workspace | Kind::Untracked => return Vec::new(), // 由 workspace::scan 找
        Kind::Entries => {}
    }
    let base = real_case(env.expand(&rule.base));
    let mut found = expand(&base, &rule.paths);
    if let Some(link) = &rule.keep_link {
        found = drop_current(&base, &env.expand(link), found);
    }
    if rule.keep_newest > 0 {
        found.sort_by(|a, b| version_cmp(b, a));
        found.drain(..rule.keep_newest.min(found.len()));
    }
    found
}

/// 磁盘不区分大小写，规则里的写法可能和实际名字不同，如 WorkBuddy 和 Workbuddy。
/// 只纠正大小写；经过符号链接的路径保持原样，留给安全检查拦下。
fn real_case(p: PathBuf) -> PathBuf {
    match fs::canonicalize(&p) {
        Ok(r) if r.to_string_lossy().to_lowercase() == p.to_string_lossy().to_lowercase() => r,
        _ => p,
    }
}

fn children(dir: &Path, segment: &str) -> Vec<PathBuf> {
    if !segment.contains(['*', '[']) {
        let p = dir.join(segment);
        return if fs::symlink_metadata(&p).is_ok() {
            vec![p]
        } else {
            Vec::new()
        };
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter(|e| {
            let name = e.file_name();
            let name = name.to_string_lossy();
            name != ".DS_Store" && rules::glob_match(segment, &name)
        })
        .map(|e| e.path())
        .collect()
}

/// 去掉正在用的版本和比它新的版本。找不到正在用的是哪个时，一个都不清。
fn drop_current(base: &Path, link: &Path, found: Vec<PathBuf>) -> Vec<PathBuf> {
    let (Ok(target), Ok(real_base)) = (fs::canonicalize(link), fs::canonicalize(base)) else {
        return Vec::new();
    };
    let Some(current) = target.strip_prefix(&real_base).ok().and_then(|r| r.components().next()) else {
        return Vec::new();
    };
    let current = base.join(current);
    found
        .into_iter()
        .filter(|p| version_cmp(p, &current) == Ordering::Less)
        .collect()
}

/// 按数字比较版本号：2.10 比 2.9 新。
fn version_cmp(a: &Path, b: &Path) -> Ordering {
    let key = |p: &Path| -> Vec<u64> {
        p.file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .split(|c: char| !c.is_ascii_digit())
            .filter_map(|s| s.parse().ok())
            .collect()
    };
    key(a).cmp(&key(b))
}
