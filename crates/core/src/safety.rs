//! 最后一道关：不管规则怎么写，这里不放行的一律不删。

use crate::env::Env;
use crate::rules::{Kind, Level, Rule};
use crate::workspace;
use std::fs;
use std::path::{Component, Path};

/// 永远不碰的位置。它们自己、里面的内容，以及包含它们的上级目录都不行。
const PROTECTED: &[&str] = &[
    ".ssh", ".gnupg", ".config", ".aws", ".kube", ".zshrc", ".zprofile", ".gitconfig", ".claude.json",
    ".claude/skills", ".claude/plugins", ".claude/agents", ".claude/commands", ".claude/hooks",
    ".claude/CLAUDE.md", ".claude/settings.json",
    ".codex/auth.json", ".codex/config.toml", ".codex/AGENTS.md", ".codex/skills", ".codex/memories",
    ".gemini/config", ".gemini/GEMINI.md", ".gemini/oauth_creds.json",
    "Desktop", "Documents", "Downloads", "Movies", "Music", "Pictures", "Library/Keychains",
    "Library/Mobile Documents", "Library/CloudStorage",
];

pub fn check(env: &Env, rule: &Rule, path: &Path) -> Result<(), String> {
    if rule.level == Level::Keep {
        return Err("这一项只提示，不清理".into());
    }
    if !path.is_absolute() || path.components().any(|c| matches!(c, Component::ParentDir | Component::CurDir)) {
        return Err("路径不规范".into());
    }
    let meta = fs::symlink_metadata(path).map_err(|_| "已经不在了".to_owned())?;
    if meta.file_type().is_symlink() {
        return Err("这是一个快捷链接，不处理".into());
    }

    // 上级目录里不能有符号链接，否则可能删到别的地方。
    let parent = path.parent().ok_or("路径不规范")?;
    let real_parent = fs::canonicalize(parent).map_err(|e| format!("打不开上级目录：{e}"))?;
    if real_parent != parent {
        return Err("路径经过符号链接，不处理".into());
    }

    let in_project = !matches!(rule.kind, Kind::Entries) || rule.auto_workspace;
    for p in PROTECTED {
        let guard = env.home.join(p);
        // 项目可以放在文稿、桌面里；这些目录本身仍然不能动。
        if in_project && matches!(*p, "Documents" | "Desktop" | "Downloads") && path.starts_with(&guard) && path != guard {
            continue;
        }
        if path.starts_with(&guard) || guard.starts_with(path) {
            return Err(format!("受保护的位置：~/{p}"));
        }
    }
    for own in [&env.data_dir, &env.archive_dir] {
        if path.starts_with(own) || own.starts_with(path) {
            return Err("扫尾自己的数据".into());
        }
    }
    if path.components().any(|c| c.as_os_str() == "memory") {
        return Err("Agent 的记忆，不处理".into());
    }

    match rule.kind {
        Kind::Entries => {
            let base = env.expand(&rule.base);
            // 大小写可能不同，按系统认定的真实路径比较。
            let base = fs::canonicalize(&base).unwrap_or(base);
            let rest = path.strip_prefix(&base).map_err(|_| "不在规则允许的目录里".to_owned())?;
            if rest.as_os_str().is_empty() {
                return Err("不能删除整个起始目录".into());
            }
        }
        Kind::Worktree => {
            let link = fs::read_to_string(path.join(".git")).unwrap_or_default();
            if !path.starts_with(&env.home) || !link.contains("/worktrees/") {
                return Err("不是 Git 工作树".into());
            }
        }
        Kind::Workspace | Kind::Untracked => {
            let depth = path.strip_prefix(&env.home).map_or(0, |r| r.components().count());
            if depth < 2 {
                return Err("不在工作目录里".into());
            }
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            if rule.kind == Kind::Workspace && !rule.paths.iter().any(|p| *p == name) {
                return Err("不是规则写明的目录".into());
            }
            if path.join(".git").exists() || workspace::tracked(path) {
                return Err("里面有进了 Git 的文件".into());
            }
        }
    }
    Ok(())
}
