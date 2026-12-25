//! 增长记录：每次扫描记一笔，用来回答"今天又用了多少，是谁用的"。

use crate::env::Env;
use crate::scan::Report;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::io::Write;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Snapshot {
    pub at: i64,
    pub free: u64,
    /// 每条规则的占用。
    pub rules: BTreeMap<String, u64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Growth {
    pub since: i64,
    /// 可用空间的变化，负数表示变少了。
    pub free_change: i64,
    /// 每个 Agent 的变化。
    pub agents: BTreeMap<String, i64>,
}

pub fn snapshot(report: &Report) -> Snapshot {
    let mut rules = BTreeMap::new();
    for i in &report.items {
        *rules.entry(i.rule.clone()).or_insert(0) += i.bytes;
    }
    Snapshot { at: report.taken_at, free: report.disk_free, rules }
}

pub fn load(env: &Env) -> Vec<Snapshot> {
    let text = fs::read_to_string(env.data_dir.join("增长记录.jsonl")).unwrap_or_default();
    text.lines().filter_map(|l| serde_json::from_str(l).ok()).collect()
}

pub fn append(env: &Env, snap: &Snapshot) -> std::io::Result<()> {
    fs::create_dir_all(&env.data_dir)?;
    let mut f = fs::OpenOptions::new().create(true).append(true).open(env.data_dir.join("增长记录.jsonl"))?;
    writeln!(f, "{}", serde_json::to_string(snap)?)
}

/// 和大约一天前比。没有满 20 小时的记录时，和最早的一次比。
pub fn growth(past: &[Snapshot], now: &Snapshot, report: &Report) -> Option<Growth> {
    let old = past.iter().rev().find(|s| now.at - s.at >= 20 * 3600).or_else(|| past.first())?;
    if now.at - old.at < 600 {
        return None;
    }
    let mut agents = BTreeMap::new();
    for r in &report.rules {
        let new = now.rules.get(&r.id).copied().unwrap_or(0) as i64;
        let before = old.rules.get(&r.id).copied().unwrap_or(0) as i64;
        *agents.entry(r.agent.clone()).or_insert(0) += new - before;
    }
    Some(Growth { since: old.at, free_change: now.free as i64 - old.free as i64, agents })
}
