//! 清理规则：从内置的 rules.toml 读取。

use serde::{Deserialize, Serialize};

const BUILTIN: &str = include_str!("../rules/rules.toml");

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Safe,
    Confirm,
    Keep,
}

impl Level {
    pub fn label(self) -> &'static str {
        match self {
            Level::Safe => "放心清",
            Level::Confirm => "要你看",
            Level::Keep => "只提示",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    #[default]
    Entries,
    Worktree,
    /// 工作目录里按名字认出来的产物，paths 写目录名。
    Workspace,
    /// 工作目录里没进 Git 的大目录。
    Untracked,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Agent {
    pub id: String,
    pub name: String,
    /// 对应的应用，用来取图标。
    pub app: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    pub id: String,
    pub agent: String,
    pub name: String,
    #[serde(default)]
    pub kind: Kind,
    pub base: String,
    pub paths: Vec<String>,
    pub level: Level,
    #[serde(default)]
    pub idle_hours: i64,
    #[serde(default)]
    pub quit: Vec<String>,
    pub keep_link: Option<String>,
    #[serde(default)]
    pub keep_newest: usize,
    #[serde(default)]
    pub rescue: bool,
    /// Agent 为每次对话自动建的工作区。
    #[serde(default)]
    pub auto_workspace: bool,
    #[serde(default)]
    pub companion: bool,
    pub why: String,
    pub effect: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct RuleSet {
    #[serde(rename = "agent")]
    pub agents: Vec<Agent>,
    #[serde(rename = "rule")]
    pub rules: Vec<Rule>,
}

impl RuleSet {
    pub fn builtin() -> Self {
        toml::from_str(BUILTIN).expect("内置规则有语法错误")
    }

    pub fn rule(&self, id: &str) -> Option<&Rule> {
        self.rules.iter().find(|r| r.id == id)
    }

    /// 清理清单（Markdown）。docs/清理清单.md 就是它的输出，避免文档和规则对不上。
    pub fn to_markdown(&self) -> String {
        let mut s = String::from(
            "# 清理清单\n\n> 本文件由 `saowei rules --md` 从规则文件生成，不要手改。要改规则，改 `crates/core/rules/rules.toml`。\n\n\
             - **放心清**：会自动重新生成，或已确认没用。默认勾选。清理时先在暂存区放 3 天，到期自动删除。\n\
             - **要你看**：可能还有用。默认不勾选。清理后一直留在暂存区，直到你自己清空。\n\
             - **只提示**：告诉你占了多少，扫尾不会动它。\n",
        );
        for a in &self.agents {
            s.push_str(&format!(
                "\n## {}\n\n| 内容 | 分级 | 位置 | 什么时候才清 | 是什么 | 清掉的影响 |\n|---|---|---|---|---|---|\n",
                a.name
            ));
            for r in self.rules.iter().filter(|r| r.agent == a.id) {
                let base = r.base.replace("{home}", "~").replace("{tmp}", "/private/tmp");
                let places: Vec<String> = match r.kind {
                    Kind::Worktree => vec!["各项目登记过的全部 Git 工作树".into()],
                    Kind::Untracked => vec!["各项目里 50M 以上、没进 Git 的目录".into()],
                    Kind::Workspace => r.paths.iter().map(|p| format!("`各项目/{p}`")).collect(),
                    Kind::Entries => r.paths.iter().map(|p| format!("`{base}/{p}`")).collect(),
                };
                s.push_str(&format!(
                    "| {} | {} | {} | {} | {} | {} |\n",
                    r.name,
                    r.level.label(),
                    places.join("<br>"),
                    r.condition(),
                    r.why,
                    r.effect
                ));
            }
        }
        s
    }
}

impl Rule {
    pub fn condition(&self) -> String {
        if self.level == Level::Keep {
            return "不清".into();
        }
        let mut c = Vec::new();
        if self.idle_hours >= 48 {
            let who = if matches!(self.kind, Kind::Workspace | Kind::Untracked) { "整个项目 " } else { "" };
            c.push(format!("{who}{} 天没有改动", self.idle_hours / 24));
        } else if self.idle_hours > 0 {
            c.push(format!("{} 小时没有改动", self.idle_hours));
        }
        if let Some(app) = self.quit.first() {
            c.push(format!("退出 {}", app.trim_end_matches(".app")));
        }
        if self.keep_link.is_some() {
            c.push("不是正在用的版本".into());
        }
        if self.keep_newest > 0 {
            c.push("不是最新的版本".into());
        }
        if self.kind == Kind::Worktree {
            c.push("没有未提交改动和独有文件".into());
        }
        if self.rescue {
            c.push("有成果时改为要你看".into());
        }
        c.push("没有程序在用".into());
        c.join("，")
    }
}

/// 匹配一段文件名：`*` 任意长度，`[0-9]` 一位数字，其他逐字比较。
pub fn glob_match(pattern: &str, name: &str) -> bool {
    if pattern.is_empty() {
        return name.is_empty();
    }
    if let Some(rest) = pattern.strip_prefix('*') {
        return (0..=name.len())
            .filter(|&i| name.is_char_boundary(i))
            .any(|i| glob_match(rest, &name[i..]));
    }
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if let Some(rest) = pattern.strip_prefix("[0-9]") {
        return first.is_ascii_digit() && glob_match(rest, chars.as_str());
    }
    let mut p = pattern.chars();
    p.next() == Some(first) && glob_match(p.as_str(), chars.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn builtin_rules_are_consistent() {
        let set = RuleSet::builtin();
        let agents: HashSet<_> = set.agents.iter().map(|a| a.id.as_str()).collect();
        let mut ids = HashSet::new();
        for r in &set.rules {
            assert!(ids.insert(&r.id), "规则重名：{}", r.id);
            assert!(agents.contains(r.agent.as_str()), "{} 的 agent 不存在", r.id);
            assert!(r.base.starts_with("{home}") || r.base.starts_with("{tmp}/"), "{}", r.id);
            assert!(!r.paths.is_empty(), "{}", r.id);
            for p in &r.paths {
                assert!(!p.starts_with('/') && p.split('/').all(|s| s != ".." && !s.is_empty()), "{}：{p}", r.id);
            }
            // 能清的规则，必须有闲置时间或退出应用这两道保护之一。
            if r.level != Level::Keep {
                assert!(r.idle_hours > 0 || !r.quit.is_empty(), "{} 没有保护条件", r.id);
            }
        }
    }

    #[test]
    fn glob() {
        assert!(glob_match("*", "任意"));
        assert!(glob_match("git-*", "git-07AkoE"));
        assert!(!glob_match("git-*", "bundled"));
        assert!(glob_match("*.jsonl", "a.b.jsonl"));
        assert!(!glob_match("*.jsonl", "a.json"));
        assert!(glob_match("[0-9]*", "2.6.3"));
        assert!(!glob_match("[0-9]*", "config.json"));
    }

    #[test]
    fn checklist_doc_is_up_to_date() {
        let doc = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/清理清单.md"))
            .expect("缺少 docs/清理清单.md");
        assert_eq!(doc, RuleSet::builtin().to_markdown(), "请重新运行 saowei rules --md > docs/清理清单.md");
    }
}
