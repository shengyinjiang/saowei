//! 每个 Agent 一共占多少：应用本身，加上它的全部数据。只看，不清。

use crate::env::Env;
use crate::fsx;
use crate::rules::{Agent, RuleSet};
use crate::scan::{self, Report};
use serde::Serialize;
use std::collections::HashSet;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize)]
pub struct AgentUsage {
    pub agent: String,
    /// 应用本身。没装应用时是 0。
    pub app: u64,
    /// 设置、会话、缓存等全部数据，包括能清的。
    pub data: u64,
    /// 有的地方没有权限读，实际会更多。
    pub partial: bool,
}

/// 几个 Agent 同时量。没有数据目录的（工作目录、共用缓存）不算。
pub fn measure(env: &Env, set: &RuleSet, report: &Report) -> Vec<AgentUsage> {
    let list: Vec<&Agent> = set.agents.iter().filter(|a| !a.data.is_empty()).collect();
    let mut out: Vec<AgentUsage> = std::thread::scope(|s| {
        let jobs: Vec<_> = list.iter().map(|a| s.spawn(|| one(env, a, report))).collect();
        jobs.into_iter().filter_map(|j| j.join().ok()).collect()
    });
    out.retain(|u| u.app + u.data > 0);
    out.sort_by_key(|u| std::cmp::Reverse(u.app + u.data));
    out
}

fn one(env: &Env, agent: &Agent, report: &Report) -> AgentUsage {
    let mut paths = scan::expand(&env.home, &agent.data);
    // 清单里有、但不在数据目录里的，也算进来。
    let mine = report.items.iter().filter(|i| report.agent_of(i) == agent.id);
    paths.extend(mine.flat_map(|i| i.all_paths().cloned()));
    let (data, a) = size(&outermost(paths));
    let app = agent
        .app
        .iter()
        .flat_map(|name| env.app_dirs.iter().map(move |d| d.join(name)).filter(|p| p.is_dir()));
    let (app, b) = size(&app.collect::<Vec<_>>());
    AgentUsage {
        agent: agent.id.clone(),
        app,
        data,
        partial: a || b,
    }
}

/// 去掉已经包含在别的目录里的，不重复算。
fn outermost(mut paths: Vec<PathBuf>) -> Vec<PathBuf> {
    paths.sort();
    let mut out: Vec<PathBuf> = Vec::new();
    for p in paths {
        if !out.last().is_some_and(|o| p.starts_with(o)) {
            out.push(p);
        }
    }
    out
}

fn size(paths: &[impl AsRef<Path>]) -> (u64, bool) {
    let mut seen = HashSet::new();
    let mut bytes = 0;
    let mut partial = false;
    for p in paths {
        let unread = fsx::walk(p.as_ref(), &mut |_, m| {
            // 硬链接的同一个文件只算一次。
            if m.is_dir() || m.nlink() < 2 || seen.insert((m.dev(), m.ino())) {
                bytes += m.blocks() * 512;
            }
        });
        partial |= unread > 0;
    }
    (bytes, partial)
}
