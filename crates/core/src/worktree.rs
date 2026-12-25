//! Git 工作树：找出来，并判断能不能安全移除。

use crate::env::Env;
use crate::i18n::Words;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// 没进 Git 也不要紧的东西：装出来的依赖和编译缓存。
/// 不含 `dist`、`build`、`out`：那里可能有打好的安装包或导出的成品，而工作树移除后找不回来。
pub const REBUILDABLE: &[&str] = &[
    "node_modules",
    "target",
    "coverage",
    "__pycache__",
    "miniprogram_npm",
    ".next",
    ".nuxt",
    ".venv",
    "venv",
    ".cache",
    ".turbo",
    ".vite",
    ".pytest_cache",
    ".DS_Store",
    "tsconfig.tsbuildinfo",
];

pub fn git(dir: &Path, args: &[&str]) -> Result<String, String> {
    let out = Command::new("/usr/bin/git")
        .arg("-C")
        .arg(dir)
        .args(["-c", "core.quotepath=false"])
        .args(args)
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .map_err(|e| crate::tr!("git 没运行起来：{e}", "Couldn't run git: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(String::from_utf8_lossy(&out.stderr)
            .lines()
            .next()
            .unwrap_or(crate::i18n::pick("git 报错", "git reported an error"))
            .to_owned())
    }
}

/// 项目里被 Git 忽略的目录。
pub fn ignored(repo: &Path) -> Vec<PathBuf> {
    // 不用 git status：它要把每个文件都核对一遍，慢十几倍。
    git(
        repo,
        &["ls-files", "--others", "--ignored", "--exclude-standard", "--directory"],
    )
    .unwrap_or_default()
    .lines()
    .map(|p| p.trim_matches('"'))
    .filter(|p| p.ends_with('/'))
    .map(|p| repo.join(p.trim_end_matches('/')))
    .collect()
}

/// 找工作树：先看各项目登记过的，再看 .claude/worktrees 里登记已经丢失的。
pub fn discover(env: &Env) -> Vec<PathBuf> {
    let mut repos = BTreeSet::new();
    let mut found = BTreeSet::new();
    for root in crate::workspace::known(env).into_keys() {
        // 工作目录本身，和它下面两层以内的 Git 项目。
        let mut level = vec![root];
        for _ in 0..3 {
            let mut deeper = Vec::new();
            for dir in &level {
                if dir.join(".git").is_dir() {
                    repos.insert(dir.clone());
                }
                for e in fs::read_dir(dir.join(".claude/worktrees"))
                    .into_iter()
                    .flatten()
                    .flatten()
                {
                    if e.path().join(".git").is_file() {
                        found.insert(e.path());
                    }
                }
                deeper.extend(
                    fs::read_dir(dir)
                        .into_iter()
                        .flatten()
                        .flatten()
                        .map(|e| e.path())
                        .filter(|p| {
                            let name = p.file_name().unwrap_or_default().to_string_lossy();
                            !name.starts_with('.') && name != "node_modules" && !p.is_symlink() && p.is_dir()
                        }),
                );
            }
            level = deeper;
        }
    }
    for repo in repos {
        found.extend(list(&repo).into_iter().filter(|p| p.starts_with(&env.home)));
    }
    found.into_iter().collect()
}

/// 一个项目登记过的工作树，不含主目录自己。
pub fn list(repo: &Path) -> Vec<PathBuf> {
    git(repo, &["worktree", "list", "--porcelain"])
        .unwrap_or_default()
        .lines()
        .filter_map(|l| l.strip_prefix("worktree "))
        .map(PathBuf::from)
        .filter(|p| p.join(".git").is_file())
        .collect()
}

/// 不能移除的原因；可以移除时返回 None。
pub fn blocker(wt: &Path) -> Option<Words> {
    let link = fs::read_to_string(wt.join(".git")).ok()?;
    let gitdir = PathBuf::from(link.trim().strip_prefix("gitdir: ").unwrap_or_default());
    let gitdir = if gitdir.is_absolute() { gitdir } else { wt.join(gitdir) };
    if !gitdir.is_dir() {
        return Some(crate::words!(
            "原来的仓库挪了位置，Git 认不出它",
            "Its repository has moved, so Git no longer knows it"
        ));
    }
    if gitdir.join("locked").exists() {
        return Some(crate::words!(
            "被锁定，可能有会话在用",
            "Locked. A session may be using it"
        ));
    }
    let status = match git(wt, &["status", "--porcelain", "--ignored"]) {
        Ok(s) => s,
        Err(e) => return Some(crate::words!("Git 读不出状态：{e}", "Git can't read its status: {e}")),
    };
    let changed = status.lines().filter(|l| !l.starts_with("!!")).count();
    if changed > 0 {
        return Some(crate::words!(
            "有 {changed} 处改动没提交",
            "{changed} uncommitted changes"
        ));
    }
    let only_here: Vec<&str> = status
        .lines()
        .filter_map(|l| l.strip_prefix("!! "))
        .map(|p| p.trim_matches('"').trim_end_matches('/'))
        .filter(|p| !p.split('/').any(|s| REBUILDABLE.contains(&s)))
        .collect();
    if let Some(first) = only_here.first() {
        return Some(crate::words!(
            "有 {} 个没进 Git 的文件，如 {first}",
            "{} files not in Git, such as {first}",
            only_here.len()
        ));
    }
    match git(wt, &["branch", "--all", "--contains", "HEAD", "--format=%(refname)"]) {
        Ok(b) if b.lines().any(|l| l.starts_with("refs/")) => None,
        _ => Some(crate::words!(
            "有提交不在任何分支上",
            "Has commits that are on no branch"
        )),
    }
}

/// 移除工作树目录，分支保留。不带 --force，有改动时 Git 自己也会拒绝。
pub fn remove(wt: &Path) -> Result<(), String> {
    if let Some(why) = blocker(wt) {
        return Err(why.now().to_owned());
    }
    let common = git(wt, &["rev-parse", "--path-format=absolute", "--git-common-dir"])?;
    let path = wt.to_string_lossy();
    git(Path::new(common.trim()), &["worktree", "remove", &path]).map(|_| ())
}
