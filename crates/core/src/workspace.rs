//! 工作目录：找出各个 Agent 在哪些目录里干过活，以及里面留下的废弃内容。
//!
//! 清单来自各 Agent 自己的记录，所以不用满硬盘乱找，也不会碰没用过 Agent 的目录。

use crate::env::Env;
use crate::fsx::{self, Usage};
use crate::rules::{Kind, RuleSet};
use crate::worktree;
use serde::Serialize;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

/// 没进 Git 的目录，达到这个大小才提示。
const BIG: u64 = 50 << 20;

#[derive(Debug, Clone, Serialize)]
pub struct Workspace {
    pub path: PathBuf,
    pub shown: String,
    /// 用过它的 Agent。
    pub agents: Vec<String>,
    pub bytes: u64,
    /// 最近一次改动，不算依赖和测试产物。
    pub newest: i64,
    pub git: bool,
    /// Agent 为某次对话自动建的，不是你自己的项目。
    pub auto: bool,
}

pub struct Leftover {
    pub rule: usize,
    pub path: PathBuf,
    pub project: PathBuf,
    /// 所在项目最近一次改动。项目还在用，里面的东西就不算废弃。
    pub project_newest: i64,
}

/// 各 Agent 记录里的位置，原样列出，不管现在还在不在。
pub fn recorded(env: &Env) -> Vec<(PathBuf, &'static str)> {
    let mut raw: Vec<(String, &'static str)> = Vec::new();
    let h = &env.home;
    if let Some(j) = json(&h.join(".claude.json")) {
        raw.extend(
            j["projects"]
                .as_object()
                .into_iter()
                .flat_map(|o| o.keys())
                .map(|k| (k.clone(), "claude")),
        );
    }
    if let Ok(t) = fs::read_to_string(h.join(".codex/config.toml"))
        && let Ok(t) = t.parse::<toml::Table>()
        && let Some(p) = t.get("projects").and_then(|p| p.as_table())
    {
        raw.extend(p.keys().map(|k| (k.clone(), "codex")));
    }
    for f in codex_logs(&h.join(".codex")) {
        if let Some(cwd) = first_line_cwd(&f) {
            raw.push((cwd, "codex"));
        }
    }
    for (app, agent) in [("Cursor", "cursor"), ("Antigravity", "antigravity")] {
        let dir = h
            .join("Library/Application Support")
            .join(app)
            .join("User/workspaceStorage");
        for e in entries(&dir) {
            if let Some(j) = json(&e.join("workspace.json")) {
                raw.extend(j["folder"].as_str().map(|s| (s.to_owned(), agent)));
            }
        }
    }
    for f in entries(&h.join(".gemini/config/projects"))
        .into_iter()
        .chain([h.join(".gemini/projects.json")])
    {
        if let Some(j) = json(&f) {
            let mut found = Vec::new();
            strings(&j, &mut found);
            raw.extend(found.into_iter().map(|s| (s, "antigravity")));
        }
    }
    raw.into_iter()
        .map(|(p, agent)| {
            let p = p.strip_prefix("file://").map_or(p.clone(), percent_decode);
            // 工作树归到它的主项目，由工作树规则处理。
            (
                PathBuf::from(p.split("/.claude/worktrees/").next().unwrap_or(&p)),
                agent,
            )
        })
        .collect()
}

/// 记录里的工作目录。已经不在的会被去掉。
pub fn known(env: &Env) -> BTreeMap<PathBuf, BTreeSet<String>> {
    let mut out: BTreeMap<PathBuf, BTreeSet<String>> = BTreeMap::new();
    for (p, agent) in recorded(env) {
        let Ok(real) = fs::canonicalize(p) else { continue };
        if real.is_dir() && usable(env, &real) {
            out.entry(real).or_default().insert(agent.to_owned());
        }
    }
    out
}

/// 整个用户目录、隐藏目录、临时目录不算工作目录，它们由别的规则管。
fn usable(env: &Env, p: &Path) -> bool {
    let Ok(rest) = p.strip_prefix(&env.home) else {
        return false;
    };
    let first = rest
        .components()
        .next()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .unwrap_or_default();
    // 直接放在用户目录下的文件夹（~/work、~/code、~/Documents 这类）通常是放项目的地方，
    // 不是项目本身，除非它自己就是一个项目。
    let is_project = [
        ".git",
        "package.json",
        "Cargo.toml",
        "pyproject.toml",
        "go.mod",
        "pom.xml",
    ]
    .iter()
    .any(|f| p.join(f).exists());
    let shallow = rest.components().count() < 2 && !is_project;
    !(first.is_empty() || first.starts_with('.') || first == "Library" || shallow)
}

/// 扫描全部工作目录。`auto` 是各 Agent 自动建的工作区。
pub fn scan(env: &Env, set: &RuleSet, auto: &[(PathBuf, String)]) -> (Vec<Workspace>, Vec<Leftover>) {
    let auto_real: Vec<(PathBuf, String)> = auto
        .iter()
        .filter_map(|(p, a)| Some((fs::canonicalize(p).ok()?, a.clone())))
        .collect();
    let mut units = known(env);
    // 自动建的工作区整个是一项，里面不再细分。
    units.retain(|p, _| !auto_real.iter().any(|(a, _)| p.starts_with(a) || a.starts_with(p)));
    let roots: Vec<PathBuf> = units.keys().cloned().collect();
    let jobs: Vec<(&PathBuf, &BTreeSet<String>)> = units.iter().collect();
    let next = AtomicUsize::new(0);
    let out = Mutex::new((Vec::new(), Vec::new()));
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| {
                while let Some((root, agents)) = jobs.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let nested: Vec<&PathBuf> = roots.iter().filter(|r| *r != *root && r.starts_with(root)).collect();
                    let (usage, left) = inspect(set, root, &nested);
                    let ws = Workspace {
                        path: (*root).clone(),
                        shown: env.display(root),
                        agents: agents.iter().cloned().collect(),
                        bytes: usage.bytes + left.iter().map(|(_, b)| b).sum::<u64>(),
                        newest: usage.newest.min(env.now),
                        git: root.join(".git").exists(),
                        auto: false,
                    };
                    let mut o = out.lock().unwrap();
                    o.0.push(ws);
                    o.1.extend(left.into_iter().map(|(l, _)| l));
                }
            });
        }
    });
    let (mut list, left) = out.into_inner().unwrap();
    for (path, agent) in auto_real {
        let u = fsx::measure(&path);
        list.push(Workspace {
            shown: env.display(&path),
            agents: vec![agent],
            bytes: u.bytes,
            newest: u.newest,
            git: false,
            auto: true,
            path,
        });
    }
    list.sort_by(|a, b| b.bytes.cmp(&a.bytes).then(a.path.cmp(&b.path)));
    (list, left)
}

/// 走一遍目录：遇到依赖、测试产物就记下来不再深入，其余算作项目自己的内容。
fn inspect(set: &RuleSet, root: &Path, nested: &[&PathBuf]) -> (Usage, Vec<(Leftover, u64)>) {
    let names: HashMap<&str, usize> = set
        .rules
        .iter()
        .enumerate()
        .filter(|(_, r)| r.kind == Kind::Workspace)
        .flat_map(|(i, r)| r.paths.iter().map(move |p| (p.as_str(), i)))
        .collect();
    let untracked = set.rules.iter().position(|r| r.kind == Kind::Untracked);
    let mut own = Usage::default();
    let mut newest: HashMap<PathBuf, i64> = HashMap::new();
    let mut found: Vec<(usize, PathBuf, PathBuf)> = Vec::new();
    // （目录，它所在的项目）
    let mut stack = vec![(root.to_path_buf(), root.to_path_buf())];
    let mut repos = Vec::new();
    while let Some((dir, mut project)) = stack.pop() {
        if dir.join(".git").is_dir() {
            project.clone_from(&dir);
            repos.push(dir.clone());
        }
        let Ok(list) = fs::read_dir(&dir) else {
            // 读不了就不知道里面有没有新改动，按"还在用"处理。
            newest.insert(project.clone(), STILL_IN_USE);
            continue;
        };
        for e in list.flatten() {
            let (path, name) = (e.path(), e.file_name().to_string_lossy().into_owned());
            let Ok(m) = fs::symlink_metadata(&path) else { continue };
            if m.is_dir() {
                if nested.contains(&&path) {
                    continue; // 另一个工作目录，它自己单独算
                }
                if path.join(".git").is_file() {
                    // 工作树或子模块：不在这里找产物，但里面的改动说明主项目还在用。
                    touch(&mut newest, &project, last_change(&path));
                    continue;
                }
                if name == ".git" {
                    own.bytes += fsx::measure(&path).bytes;
                    continue;
                }
                if let Some(&rule) = names.get(name.as_str())
                    && looks_generated(&dir, &path, &name)
                {
                    found.push((rule, path, project.clone()));
                    continue;
                }
                stack.push((path, project.clone()));
            } else {
                use std::os::unix::fs::MetadataExt;
                own.files += 1;
                own.bytes += m.blocks() * 512;
                if name != ".DS_Store" {
                    // 只看内容改动时间，避免索引、备份软件碰一下就算"还在用"。
                    let t = newest.entry(project.clone()).or_insert(0);
                    *t = (*t).max(m.mtime());
                }
            }
        }
    }
    // 放在别处的工作树（不在项目目录里）也一样算。
    for repo in &repos {
        for wt in worktree::list(repo) {
            touch(&mut newest, repo, last_change(&wt));
        }
    }
    own.newest = newest.values().copied().max().unwrap_or(0);

    if let Some(rule) = untracked {
        for repo in &repos {
            for path in worktree::ignored(repo) {
                let covered = found
                    .iter()
                    .any(|(_, p, _)| p.starts_with(&path) || path.starts_with(p));
                let foreign = nested.iter().any(|n| n.starts_with(&path)) || has_repo(&path);
                if !covered && !foreign && path.is_dir() && fsx::measure(&path).bytes >= BIG {
                    found.push((rule, path, repo.clone()));
                }
            }
        }
    }
    let mut left = Vec::new();
    for (rule, path, project) in found {
        // 里面有进了 Git 的文件，说明是项目的一部分。
        if tracked(&path) {
            own.bytes += fsx::measure(&path).bytes;
            continue;
        }
        // 没进 Git 的大目录前面已经算在项目里了，不重复加。
        let bytes = if Some(rule) == untracked {
            0
        } else {
            fsx::measure(&path).bytes
        };
        let project_newest = newest.get(&project).copied().unwrap_or(0);
        left.push((
            Leftover {
                rule,
                path,
                project,
                project_newest,
            },
            bytes,
        ));
    }
    (own, left)
}

/// 表示"肯定还在用"的时间，比任何真实时间都晚。
const STILL_IN_USE: i64 = i64::MAX / 4;

/// 扫描之后项目里的代码又改过，或者现在读不全。清理前用它再确认一次。
pub fn changed_since(project: &Path, at: i64) -> bool {
    last_change(project) > at || worktree::list(project).iter().any(|wt| last_change(wt) > at)
}

fn touch(newest: &mut HashMap<PathBuf, i64>, project: &Path, at: i64) {
    let t = newest.entry(project.to_path_buf()).or_insert(0);
    *t = (*t).max(at);
}

/// 目录里源文件最近一次改动，不看依赖和编译缓存。
fn last_change(root: &Path) -> i64 {
    use std::os::unix::fs::MetadataExt;
    let mut newest = 0;
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(list) = fs::read_dir(&dir) else {
            return STILL_IN_USE;
        };
        for e in list.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let Ok(m) = fs::symlink_metadata(e.path()) else {
                continue;
            };
            if m.is_dir() {
                if name != ".git" && !worktree::REBUILDABLE.contains(&name.as_str()) {
                    stack.push(e.path());
                }
            } else if name != ".DS_Store" && name != ".git" {
                newest = newest.max(m.mtime());
            }
        }
    }
    newest
}

/// 名字对上还不够，旁边要有相应的项目文件，才认定是生成出来的。
fn looks_generated(parent: &Path, path: &Path, name: &str) -> bool {
    let has = |f: &str| parent.join(f).exists();
    match name {
        "node_modules" => {
            has("package.json") || path.join(".package-lock.json").exists() || path.join(".pnpm").exists()
        }
        // 虚拟环境要有依赖清单才算能重装；手动装的包删掉后未必还原得了。
        ".venv" | "venv" => {
            path.join("pyvenv.cfg").exists()
                && [
                    "requirements.txt",
                    "pyproject.toml",
                    "uv.lock",
                    "poetry.lock",
                    "Pipfile",
                    "setup.py",
                ]
                .iter()
                .any(|f| has(f))
        }
        "target" => has("Cargo.toml") || has("pom.xml"),
        "Pods" => has("Podfile"),
        "dist" | "build" | "out" | "coverage" | "test-results" | "playwright-report" | "miniprogram_npm" => [
            "package.json",
            "Cargo.toml",
            "pyproject.toml",
            "setup.py",
            "build.gradle",
            "project.config.json",
        ]
        .iter()
        .any(|f| has(f)),
        _ => true,
    }
}

/// 目录里有没有进了 Git 的文件。不在 Git 项目里算没有；查不出来算有。
pub fn tracked(path: &Path) -> bool {
    let Some(parent) = path.parent() else { return true };
    if !parent.ancestors().any(|a| a.join(".git").exists()) {
        return false;
    }
    worktree::git(parent, &["ls-files", "--", &path.to_string_lossy()]).map_or(true, |s| !s.trim().is_empty())
}

fn has_repo(path: &Path) -> bool {
    let mut yes = false;
    fsx::walk(path, &mut |p, _| yes |= p.file_name().is_some_and(|n| n == ".git"));
    yes
}

fn json(p: &Path) -> Option<Value> {
    serde_json::from_slice(&fs::read(p).ok()?).ok()
}

fn entries(dir: &Path) -> Vec<PathBuf> {
    fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .collect()
}

fn strings(v: &Value, out: &mut Vec<String>) {
    let mut push = |s: &str| {
        if s.starts_with('/') || s.starts_with("file:///") {
            out.push(s.to_owned());
        }
    };
    match v {
        Value::String(s) => push(s),
        Value::Array(a) => a.iter().for_each(|x| strings(x, out)),
        Value::Object(o) => {
            o.keys().for_each(|k| push(k));
            o.values().for_each(|x| strings(x, out));
        }
        _ => {}
    }
}

fn codex_logs(codex: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for dir in ["sessions", "archived_sessions"] {
        fsx::walk(&codex.join(dir), &mut |p, m| {
            if m.is_file() && p.extension().is_some_and(|e| e == "jsonl") {
                out.push(p.to_path_buf());
            }
        });
    }
    out
}

fn first_line_cwd(p: &Path) -> Option<String> {
    let mut line = String::new();
    BufReader::new(fs::File::open(p).ok()?).read_line(&mut line).ok()?;
    let j: Value = serde_json::from_str(&line).ok()?;
    j["payload"]["cwd"].as_str().map(str::to_owned)
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let (mut out, mut i) = (Vec::with_capacity(b.len()), 0);
    while i < b.len() {
        let hex = b
            .get(i + 1..i + 3)
            .and_then(|h| std::str::from_utf8(h).ok())
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        match (b[i], hex) {
            (b'%', Some(v)) => {
                out.push(v);
                i += 3;
            }
            (c, _) => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}
