//! 在临时目录里走完整流程：扫描、清理、暂存、恢复。

use saowei_core::clean::{self, Options, Outcome};
use saowei_core::env::{Env, unix_now};
use saowei_core::inuse::InUse;
use saowei_core::log::{self, Action};
use saowei_core::rules::RuleSet;
use saowei_core::scan::{self, Item, Report, Status};
use saowei_core::{apps, auto, fsx, history, keep, quarantine, usage};
use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::Command;

struct Lab {
    _dir: tempfile::TempDir,
    env: Env,
    set: RuleSet,
}

impl Lab {
    /// 时间拨快 `days` 天，刚建的文件就变成了旧文件。
    fn new(days: i64) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(dir.path()).unwrap();
        let env = Env::rooted(&root, unix_now() + days * 86400);
        fs::create_dir_all(&env.home).unwrap();
        fs::create_dir_all(&env.tmp).unwrap();
        Self {
            _dir: dir,
            env,
            set: RuleSet::builtin(),
        }
    }
    fn home(&self, p: &str, body: &str) -> PathBuf {
        write(&self.env.home.join(p), body)
    }
    fn session(&self, id: &str, file: &str) -> PathBuf {
        let d = self.env.tmp.join(format!("claude-{}/s/{id}", self.env.uid));
        write(&d.join("scratchpad").join(file), "内容");
        d
    }
    fn scan(&self) -> Report {
        self.scan_with(&InUse::none())
    }
    fn scan_with(&self, u: &InUse) -> Report {
        scan::run_with(&self.env, &self.set, u)
    }
    fn clean(&self, r: &Report, item: &Item, rescue: bool) -> clean::Summary {
        clean::run_with(
            &self.env,
            r,
            std::slice::from_ref(&item.id),
            &Options {
                rescue,
                now: false,
                auto: false,
            },
            &InUse::none(),
        )
    }
}

fn write(p: &Path, body: &str) -> PathBuf {
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, body).unwrap();
    p.to_path_buf()
}

fn item<'a>(r: &'a Report, path: &Path) -> &'a Item {
    r.items
        .iter()
        .find(|i| i.path == path)
        .unwrap_or_else(|| panic!("没扫到 {}", path.display()))
}

#[test]
fn deletes_idle_session_and_keeps_recent_one() {
    let old = Lab::new(10);
    let dir = old.session("111111111111", "a.js");
    let r = old.scan();
    let i = item(&r, &dir);
    assert_eq!(i.status, Status::Ready);
    assert!(i.preselect && !i.quarantine);
    let s = old.clean(&r, i, false);
    assert!(matches!(s.lines[0].outcome, Outcome::Stashed), "{s:?}");
    assert!(!dir.exists());

    let fresh = Lab::new(0);
    let dir = fresh.session("222222222222", "a.js");
    let r = fresh.scan();
    assert_eq!(item(&r, &dir).status, Status::Recent);
    let s = fresh.clean(&r, item(&r, &dir), false);
    assert!(matches!(s.lines[0].outcome, Outcome::Skipped(_)));
    assert!(dir.exists());
}

#[test]
fn outcome_is_saved_then_stashed_then_restored() {
    let lab = Lab::new(10);
    let dir = lab.session("333333333333", "复核/报告.md");
    let r = lab.scan();
    let i = item(&r, &dir);
    assert_eq!(i.status, Status::HasOutcome);
    assert!(!i.preselect && i.quarantine);
    let s = lab.clean(&r, i, true);
    assert_eq!(s.rescued, 1);
    let saved = s
        .archive
        .unwrap()
        .join("会话临时目录/333333333333/scratchpad/复核/报告.md");
    assert_eq!(fs::read_to_string(saved).unwrap(), "内容");
    assert!(!dir.exists());

    let list = quarantine::list(&lab.env);
    assert_eq!(list.len(), 1);
    quarantine::restore(&lab.env, &list[0].id).unwrap();
    assert_eq!(fs::read_to_string(dir.join("scratchpad/复核/报告.md")).unwrap(), "内容");
    assert!(quarantine::list(&lab.env).is_empty());
}

#[test]
fn safe_items_wait_three_days_and_everything_is_logged() {
    let mut lab = Lab::new(40);
    let tmp = lab.session("121212121212", "big.js");
    let image = lab
        .home(".codex/generated_images/a/1.png", "图")
        .parent()
        .unwrap()
        .to_path_buf();
    let r = lab.scan();
    lab.clean(&r, item(&r, &tmp), false);
    lab.clean(&r, item(&r, &image), false);
    assert_eq!(quarantine::list(&lab.env).len(), 2);

    // 没到 3 天，不删。
    lab.env.now += 3 * 86400 - 60;
    quarantine::purge_expired(&lab.env);
    assert_eq!(quarantine::list(&lab.env).len(), 2);

    // 到期只删"放心清"的，"要你看"的一直留着。
    lab.env.now += 60;
    let (freed, errors) = quarantine::purge_expired(&lab.env);
    assert!(freed > 0 && errors.is_empty());
    let left = quarantine::list(&lab.env);
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].from, std::slice::from_ref(&image));
    lab.env.now += 400 * 86400;
    quarantine::purge_expired(&lab.env);
    quarantine::restore(&lab.env, &left[0].id).unwrap();
    assert!(image.join("1.png").exists());

    let log = log::load(&lab.env);
    let actions: Vec<Action> = log.iter().map(|r| r.action).collect();
    assert_eq!(
        actions,
        [Action::Restored, Action::Expired, Action::Stashed, Action::Stashed]
    );
    assert_eq!(log[1].from, [tmp]);
    assert_eq!(log[1].biggest, ["scratchpad/big.js"]);
    assert!(log[1].auto && !log[0].auto);
}

#[test]
fn delete_now_skips_the_wait_but_not_for_confirm_items() {
    let lab = Lab::new(40);
    let tmp = lab.session("131313131313", "a.js");
    let image = lab
        .home(".codex/generated_images/a/1.png", "图")
        .parent()
        .unwrap()
        .to_path_buf();
    // 只读目录也要删得掉。
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(tmp.join("scratchpad"), fs::Permissions::from_mode(0o500)).unwrap();
    let r = lab.scan();
    let ids = [item(&r, &tmp).id.clone(), item(&r, &image).id.clone()];
    let s = clean::run_with(
        &lab.env,
        &r,
        &ids,
        &Options {
            rescue: false,
            now: true,
            auto: false,
        },
        &InUse::none(),
    );
    let of = |p: &Path| &s.lines.iter().find(|l| l.id == item(&r, p).id).unwrap().outcome;
    assert!(
        matches!(of(&tmp), Outcome::Deleted) && matches!(of(&image), Outcome::Quarantined),
        "{s:?}"
    );
    assert_eq!(quarantine::list(&lab.env).len(), 1);
}

#[test]
fn nothing_is_touched_when_the_log_cannot_be_written() {
    let lab = Lab::new(10);
    let dir = lab.session("141414141414", "a.js");
    let r = lab.scan();
    fs::create_dir_all(lab.env.data_dir.join("清理记录.jsonl")).unwrap();
    let s = lab.clean(&r, item(&r, &dir), false);
    assert!(matches!(s.lines[0].outcome, Outcome::Failed(_)));
    assert!(dir.join("scratchpad/a.js").exists());
}

#[test]
fn auto_needs_a_manual_clean_first() {
    let lab = Lab::new(10);
    let dir = lab.session("151515151515", "a.js");
    assert!(!auto::allowed(&lab.env));
    assert!(auto::enable(&lab.env, Path::new("/bin/ls")).is_err());
    let r = lab.scan();
    lab.clean(&r, item(&r, &dir), false);
    assert!(auto::allowed(&lab.env));

    let first = auto::lock(&lab.env).unwrap();
    assert!(auto::lock(&lab.env).is_err());
    drop(first);
    assert!(auto::lock(&lab.env).is_ok());
}

#[test]
fn every_rule_has_english() {
    let set = RuleSet::builtin();
    let has_chinese = |s: &str| s.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c));
    for a in &set.agents {
        assert!(!a.name_en.is_empty() && !has_chinese(&a.name_en), "{}", a.id);
    }
    for r in &set.rules {
        for text in [&r.name_en, &r.why_en, &r.effect_en] {
            assert!(!text.is_empty() && !has_chinese(text), "{} 缺英文", r.id);
        }
    }
}

#[test]
fn occupied_items_can_be_saved_elsewhere() {
    let lab = Lab::new(60);
    let repo = idle_project(&lab);
    let deps = repo.join("node_modules");
    let r = lab.scan();
    lab.clean(&r, item(&r, &deps), false);
    let id = quarantine::list(&lab.env)[0].id.clone();
    assert!(!quarantine::occupied(&lab.env, &id));
    write(&deps.join("new.js"), "新的");
    assert!(quarantine::occupied(&lab.env, &id));

    // 目标里已经有同名的，换个名字，两边都不覆盖。
    let dest = lab.env.home.join("放这里");
    write(&dest.join("node_modules/mine.js"), "我的");
    assert!(quarantine::restore_to(&lab.env, &id, &lab.env.data_dir).is_err());
    let to = quarantine::restore_to(&lab.env, &id, &dest).unwrap();
    let name = format!("{}-node_modules", repo.file_name().unwrap().to_string_lossy());
    assert!(to.len() == 1 && to[0].ends_with(name) && to[0].is_dir());
    assert!(dest.join("node_modules/mine.js").exists() && deps.join("new.js").exists());
    assert!(quarantine::list(&lab.env).is_empty());
}

#[test]
fn restore_never_overwrites() {
    let lab = Lab::new(10);
    let dir = lab.session("444444444444", "成片.mp4");
    let r = lab.scan();
    lab.clean(&r, item(&r, &dir), false);
    write(&dir.join("new.txt"), "新的");
    let id = &quarantine::list(&lab.env)[0].id;
    assert!(quarantine::restore(&lab.env, id).is_err());
    assert_eq!(fs::read_to_string(dir.join("new.txt")).unwrap(), "新的");
    assert_eq!(quarantine::list(&lab.env).len(), 1);
}

#[test]
fn skips_when_in_use_or_app_open() {
    let lab = Lab::new(10);
    let dir = lab.session("555555555555", "a.js");
    let cache = lab.env.home.join("Library/Application Support/Claude/GPUCache");
    write(&cache.join("x"), "x");
    let u = InUse::from_text(
        &format!("n{}/scratchpad/a.js\n", dir.display()),
        "",
        "/Applications/Claude.app/Contents/MacOS/Claude\n",
    );
    let r = lab.scan_with(&u);
    assert_eq!(item(&r, &dir).status, Status::InUse);
    assert_eq!(item(&r, &cache).status, Status::NeedsQuit("Claude".into()));

    // 扫描时没人用，动手前才开始用，也要跳过。
    let r = lab.scan();
    let ids = [item(&r, &dir).id.clone(), item(&r, &cache).id.clone()];
    let s = clean::run_with(
        &lab.env,
        &r,
        &ids,
        &Options {
            rescue: false,
            now: false,
            auto: false,
        },
        &u,
    );
    assert!(
        s.lines.iter().all(|l| matches!(l.outcome, Outcome::Skipped(_))),
        "{s:?}"
    );
    assert!(dir.exists() && cache.exists());
}

#[test]
fn skips_when_changed_after_scan() {
    let lab = Lab::new(10);
    let dir = lab.session("666666666666", "a.js");
    let r = lab.scan();
    std::thread::sleep(std::time::Duration::from_millis(1100));
    write(&dir.join("scratchpad/b.js"), "刚写的");
    let s = lab.clean(&r, item(&r, &dir), false);
    assert!(matches!(s.lines[0].outcome, Outcome::Skipped(_)));
    assert!(dir.join("scratchpad/b.js").exists());
}

#[test]
fn never_follows_symlinks() {
    let lab = Lab::new(10);
    let precious = lab.home("重要/文件.txt", "别删");
    // 会话目录里的链接：只删链接，不动目标。
    let dir = lab.session("777777777777", "a.js");
    symlink(precious.parent().unwrap(), dir.join("link")).unwrap();
    // 会话目录本身就是链接：不处理。
    let fake = dir.parent().unwrap().join("888888888888");
    symlink(precious.parent().unwrap(), &fake).unwrap();
    let r = lab.scan();
    assert!(matches!(item(&r, &fake).status, Status::Protected(_)));
    lab.clean(&r, item(&r, &dir), false);
    assert!(!dir.exists());
    assert_eq!(fs::read_to_string(&precious).unwrap(), "别删");

    // 起始目录被换成链接：里面的东西都不处理。
    let lab = Lab::new(10);
    let real = lab.home("别处/x/a", "别删");
    fs::create_dir_all(lab.env.home.join(".claude")).unwrap();
    symlink(lab.env.home.join("别处"), lab.env.home.join(".claude/file-history")).unwrap();
    let r = lab.scan();
    let i = item(&r, &lab.env.home.join(".claude/file-history/x"));
    assert!(matches!(i.status, Status::Protected(_)));
    lab.clean(&r, i, false);
    assert!(real.exists());
}

#[test]
fn old_versions_keep_current_and_newer() {
    let lab = Lab::new(10);
    for v in ["2.1.9", "2.1.10", "2.1.11"] {
        lab.home(&format!(".local/share/claude/versions/{v}"), "bin");
    }
    let versions = lab.env.home.join(".local/share/claude/versions");
    let scanned = |lab: &Lab| -> Vec<PathBuf> {
        lab.scan()
            .items
            .into_iter()
            .filter(|i| i.rule == "claude-old-version")
            .map(|i| i.path)
            .collect()
    };
    // 不知道正在用哪个，一个都不列。
    assert!(scanned(&lab).is_empty());
    fs::create_dir_all(lab.env.home.join(".local/bin")).unwrap();
    symlink(versions.join("2.1.10"), lab.env.home.join(".local/bin/claude")).unwrap();
    assert_eq!(scanned(&lab), vec![versions.join("2.1.9")]);
}

#[test]
fn transcript_goes_with_its_folder_and_memory_stays() {
    let lab = Lab::new(60);
    let log = lab.home(".claude/projects/-p/abc.jsonl", "{}");
    let side = lab.home(".claude/projects/-p/abc/tool-results/1.txt", "x");
    let memory = lab.home(".claude/projects/-p/memory/MEMORY.md", "记忆");
    let r = lab.scan();
    let i = item(&r, &log);
    assert_eq!(i.extra.len(), 1);
    assert!(!i.preselect);
    lab.clean(&r, i, false);
    assert!(!log.exists() && !side.exists() && memory.exists());
    quarantine::restore(&lab.env, &quarantine::list(&lab.env)[0].id).unwrap();
    assert!(log.exists() && side.exists());
}

#[test]
fn keep_items_cannot_be_cleaned() {
    let lab = Lab::new(400);
    let vm = lab
        .home("Library/Application Support/Claude/vm_bundles/x", "vm")
        .parent()
        .unwrap()
        .to_path_buf();
    let r = lab.scan();
    let s = lab.clean(&r, item(&r, &vm), false);
    assert!(matches!(s.lines[0].outcome, Outcome::Skipped(_)));
    assert!(vm.exists());
}

fn git(dir: &Path, args: &[&str]) {
    let ok = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.com",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .output()
        .unwrap();
    assert!(
        ok.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&ok.stderr)
    );
}

#[test]
fn worktrees() {
    let lab = Lab::new(10);
    let repo = lab.env.home.join("work/repo");
    write(&repo.join("a.txt"), "a");
    write(&repo.join(".gitignore"), "node_modules\n.env\ndist\n");
    git(&repo, &["init", "-q"]);
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-qm", "1"]);
    let wt = |n: &str| repo.join(".claude/worktrees").join(n);
    for n in ["clean", "dirty", "secret", "loose"] {
        git(&repo, &["worktree", "add", "-q", "-b", n, wt(n).to_str().unwrap()]);
    }
    // 不在 .claude/worktrees 里的工作树也要找到。
    let outside = lab.env.home.join("work/repo-release");
    git(
        &repo,
        &["worktree", "add", "-q", "-b", "outside", outside.to_str().unwrap()],
    );
    write(&wt("clean").join("node_modules/x/i.js"), "x");
    // 打包成品没进 Git，移除工作树后找不回来，所以不能移除。
    git(
        &repo,
        &["worktree", "add", "-q", "-b", "built", wt("built").to_str().unwrap()],
    );
    write(&wt("built").join("dist/安装包.dmg"), "成品");
    write(&wt("dirty").join("a.txt"), "改了");
    write(&wt("secret").join(".env"), "K=1");
    git(&wt("loose"), &["checkout", "-q", "--detach"]);
    git(&wt("loose"), &["commit", "-q", "--allow-empty", "-m", "只在这里"]);
    lab.home(
        ".claude.json",
        &format!(r#"{{"projects":{{"{}":{{}}}}}}"#, repo.display()),
    );

    let r = lab.scan();
    assert_eq!(item(&r, &wt("clean")).status, Status::Ready);
    assert_eq!(item(&r, &outside).status, Status::Ready);
    assert!(r.items.iter().all(|i| i.path != repo));
    for n in ["dirty", "secret", "loose", "built"] {
        assert!(matches!(item(&r, &wt(n)).status, Status::Protected(_)), "{n}");
    }
    let s = lab.clean(&r, item(&r, &wt("clean")), false);
    assert!(matches!(s.lines[0].outcome, Outcome::Deleted), "{s:?}");
    assert!(!wt("clean").exists());
    git(&repo, &["rev-parse", "--verify", "clean"]);
}

#[test]
fn workspace_leftovers() {
    // 项目很久没动：依赖可以清；进了 Git 的 dist 是项目的一部分，不列。
    let lab = Lab::new(60);
    let repo = lab.env.home.join("work/站点");
    write(&repo.join("package.json"), "{}");
    write(&repo.join(".gitignore"), "node_modules\nmovie\n.playwright-mcp\n");
    write(&repo.join("dist/index.html"), "成品");
    git(&repo, &["init", "-q"]);
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-qm", "1"]);
    write(&repo.join("node_modules/x/i.js"), "x");
    write(&repo.join(".playwright-mcp/1.png"), "x");
    write(&repo.join("普通/node_modules/手写.txt"), "只是重名");
    fs::create_dir_all(repo.join("movie")).unwrap();
    fs::write(repo.join("movie/片段.bin"), vec![1u8; 51 << 20]).unwrap();
    lab.home(
        ".codex/config.toml",
        &format!("[projects.\"{}\"]\ntrust_level = \"trusted\"\n", repo.display()),
    );

    let r = lab.scan();
    let ws = r.workspaces.iter().find(|w| w.path == repo).unwrap();
    assert_eq!(ws.agents, ["codex"]);
    assert!(ws.git && ws.bytes > 51 << 20 && ws.bytes < 60 << 20);
    let deps = item(&r, &repo.join("node_modules"));
    assert!(deps.preselect && deps.workspace.as_deref() == Some(repo.as_path()));
    assert!(item(&r, &repo.join(".playwright-mcp")).preselect);
    let movie = item(&r, &repo.join("movie"));
    assert!(movie.quarantine && !movie.preselect && movie.status == Status::Ready);
    for p in ["dist", "普通/node_modules"] {
        assert!(r.items.iter().all(|i| i.path != repo.join(p)), "{p}");
    }
    let s = lab.clean(&r, deps, false);
    assert!(matches!(s.lines[0].outcome, Outcome::Stashed), "{s:?}");
    assert!(repo.join("dist/index.html").exists() && !repo.join("node_modules").exists());
}

/// 一个闲置项目，里面有可以清的依赖。
fn idle_project(lab: &Lab) -> PathBuf {
    let repo = lab.env.home.join("work/site");
    write(&repo.join("package.json"), "{}");
    write(&repo.join("node_modules/x/i.js"), "x");
    lab.home(
        ".claude.json",
        &format!(r#"{{"projects":{{"{}":{{}}}}}}"#, repo.display()),
    );
    repo
}

#[test]
fn code_changed_after_scan_keeps_its_dependencies() {
    let lab = Lab::new(60);
    let repo = idle_project(&lab);
    let r = lab.scan();
    let deps = item(&r, &repo.join("node_modules"));
    assert!(deps.preselect);
    std::thread::sleep(std::time::Duration::from_millis(1100));
    write(&repo.join("src/main.js"), "扫描之后写的");
    let s = lab.clean(&r, deps, false);
    assert!(matches!(s.lines[0].outcome, Outcome::Skipped(_)), "{s:?}");
    assert!(repo.join("node_modules/x/i.js").exists());
}

#[test]
fn kept_things_are_never_cleaned() {
    let lab = Lab::new(60);
    let repo = idle_project(&lab);
    let deps = repo.join("node_modules");
    let old = lab.scan();
    assert!(item(&old, &deps).preselect);

    // 设了整个项目：里面的也不清，用设之前的扫描结果也一样。
    keep::set(&lab.env, &repo, true).unwrap();
    let mut r = lab.scan();
    assert!(item(&r, &deps).status == Status::Kept && !item(&r, &deps).preselect);
    assert!(matches!(
        lab.clean(&old, item(&old, &deps), false).lines[0].outcome,
        Outcome::Skipped(_)
    ));
    assert!(deps.exists());

    // 名单里的东西，包着它的目录也不能清。
    keep::set(&lab.env, &repo, false).unwrap();
    keep::set(&lab.env, &deps.join("x"), true).unwrap();
    r.apply_keep(&keep::load(&lab.env));
    assert_eq!(item(&r, &deps).status, Status::Kept);

    // 取消后不用重新扫描就恢复原样。
    keep::set(&lab.env, &deps.join("x"), false).unwrap();
    r.apply_keep(&keep::load(&lab.env));
    assert!(item(&r, &deps).preselect);

    // 名单坏了，当作全都要留，也不去改它。
    let file = lab.env.data_dir.join("别清.json");
    fs::write(&file, "{坏的").unwrap();
    assert_eq!(item(&lab.scan(), &deps).status, Status::Kept);
    assert!(matches!(
        lab.clean(&r, item(&r, &deps), false).lines[0].outcome,
        Outcome::Skipped(_)
    ));
    assert!(keep::set(&lab.env, &repo, true).is_err());
    assert_eq!(fs::read_to_string(&file).unwrap(), "{坏的");
}

#[test]
fn usage_counts_the_app_and_all_data_once() {
    let lab = Lab::new(60);
    let big = |p: &str, mb: usize| write(&lab.env.home.join(p), &"x".repeat(mb << 20));
    big("Applications/Claude.app/x", 3);
    big(".claude/projects/-a/1.jsonl", 2);
    big(".claude/别的/y", 1);
    big(".codex/x", 1);
    big("work/我的项目/z", 5);
    fs::hard_link(
        lab.env.home.join(".claude/别的/y"),
        lab.env.home.join(".claude/别的/y2"),
    )
    .unwrap();
    let u = usage::measure(&lab.env, &lab.set, &lab.scan());
    let names: Vec<_> = u.iter().map(|x| x.agent.as_str()).collect();
    assert_eq!(names, ["claude", "codex"]);
    assert_eq!((u[0].app >> 20, u[0].data >> 20), (3, 3));
    assert_eq!((u[1].app, u[1].data >> 20), (0, 1));
}

#[test]
fn cleaning_reports_progress() {
    let lab = Lab::new(60);
    let repo = idle_project(&lab);
    write(&repo.join(".venv/pyvenv.cfg"), "x");
    let r = lab.scan();
    let ids: Vec<String> = r.items.iter().filter(|i| i.preselect).map(|i| i.id.clone()).collect();
    let opts = Options {
        rescue: false,
        now: true,
        auto: false,
    };
    let mut steps = Vec::new();
    let s = clean::run_all(&lab.env, &r, &ids, &opts, &InUse::none(), &mut |p| steps.push(p));
    assert_eq!(steps.len(), ids.len() + 1);
    assert!(steps[0].done == 0 && !steps[0].shown.is_empty());
    assert!(
        steps
            .windows(2)
            .all(|w| w[0].part <= w[1].part && w[0].cleaned <= w[1].cleaned)
    );
    let end = steps.last().unwrap();
    assert!(end.done == end.total && end.part == 1.0 && end.cleaned == s.deleted);
}

#[test]
fn places_without_permission_are_reported() {
    use std::os::unix::fs::PermissionsExt;
    let lab = Lab::new(60);
    let mode = |p: &Path, m: u32| fs::set_permissions(p, fs::Permissions::from_mode(m)).unwrap();
    let docs = lab.env.home.join("Documents");
    let inside = docs.join("项目");
    let other = lab.env.home.join("work/锁住的");
    write(&inside.join("a.js"), "x");
    write(&docs.join("Codex/2026-01-01/x/a.js"), "x");
    write(&other.join("a.js"), "x");
    lab.home(
        ".claude.json",
        &format!(
            r#"{{"projects":{{"{}":{{}},"{}":{{}},"/已经/不在了":{{}}}}}}"#,
            inside.display(),
            other.display()
        ),
    );
    assert!(lab.scan().blocked.is_empty());
    mode(&docs, 0);
    mode(&other, 0);
    let r = lab.scan();
    mode(&docs, 0o755);
    mode(&other, 0o755);
    let got: Vec<_> = r.blocked.iter().map(|b| (b.shown.as_str(), b.privacy)).collect();
    assert_eq!(got, [("~/Documents", true), ("~/work/锁住的", false)]);
}

#[test]
fn active_project_keeps_its_dependencies() {
    let lab = Lab::new(10);
    let repo = lab.env.home.join("work/site");
    write(&repo.join("package.json"), "{}");
    write(&repo.join("node_modules/x/i.js"), "x");
    lab.home(
        ".claude.json",
        &format!(r#"{{"projects":{{"{}":{{}}}}}}"#, repo.display()),
    );
    let deps = repo.join("node_modules");
    let r = lab.scan();
    let i = item(&r, &deps);
    assert!(i.status == Status::Active && !i.preselect);

    // 自动清理不碰；有程序打开着的，自己选了也不清。
    let go = |auto: bool, inuse: &InUse| {
        let opts = Options {
            rescue: false,
            now: false,
            auto,
        };
        clean::run_with(&lab.env, &r, std::slice::from_ref(&i.id), &opts, inuse);
        !deps.exists()
    };
    assert!(!go(true, &InUse::none()));
    let open = InUse::from_text(&format!("n{}\n", deps.join("x/i.js").display()), "", "/bin/zsh\n");
    assert!(!go(false, &open));
    // 自己选的能清，项目刚改过也一样，代码不动。
    write(&repo.join("new.js"), "x");
    assert!(go(false, &InUse::none()));
    assert!(repo.join("package.json").exists());
}

#[test]
fn work_in_a_worktree_keeps_the_main_project_active() {
    // 时间拨快 60 天：主项目和它的工作树都闲置了，依赖可以清。
    let lab = Lab::new(60);
    let repo = lab.env.home.join("work/site");
    write(&repo.join("package.json"), "{}");
    write(&repo.join(".gitignore"), "node_modules\n");
    write(&repo.join("node_modules/x/i.js"), "x");
    git(&repo, &["init", "-q"]);
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-qm", "1"]);
    let outside = lab.env.home.join("work/site-wt");
    git(
        &repo,
        &["worktree", "add", "-q", "-b", "task", outside.to_str().unwrap()],
    );
    lab.home(
        ".claude.json",
        &format!(r#"{{"projects":{{"{}":{{}}}}}}"#, repo.display()),
    );
    let deps = repo.join("node_modules");
    assert_eq!(item(&lab.scan(), &deps).status, Status::Ready);

    // 只在工作树里改了文件，主项目没动：主项目也算还在用，依赖不能清。
    let just_now = std::time::UNIX_EPOCH + std::time::Duration::from_secs(lab.env.now as u64);
    fs::File::options()
        .write(true)
        .open(outside.join("package.json"))
        .unwrap()
        .set_modified(just_now)
        .unwrap();
    assert_eq!(item(&lab.scan(), &deps).status, Status::Active);
}

#[test]
fn virtualenv_without_a_manifest_is_left_alone() {
    let lab = Lab::new(60);
    let (a, b) = (lab.env.home.join("work/a"), lab.env.home.join("work/b"));
    write(&a.join(".venv/pyvenv.cfg"), "home = x");
    write(&a.join("main.py"), "x");
    write(&b.join(".venv/pyvenv.cfg"), "home = x");
    write(&b.join("requirements.txt"), "x");
    lab.home(
        ".claude.json",
        &format!(r#"{{"projects":{{"{}":{{}},"{}":{{}}}}}}"#, a.display(), b.display()),
    );
    let r = lab.scan();
    assert!(r.items.iter().all(|i| i.path != a.join(".venv")));
    assert!(item(&r, &b.join(".venv")).preselect);
}

#[test]
fn auto_workspace_in_documents() {
    let lab = Lab::new(40);
    lab.home("Documents/Codex/2026-09-01/new-chat/方案.docx", "x");
    let mine = lab.home("Documents/我的/重要.docx", "x");
    let dir = lab.env.home.join("Documents/Codex/2026-09-01/new-chat");
    let r = lab.scan();
    assert!(r.workspaces.iter().any(|w| w.auto && w.path == dir));
    let s = lab.clean(&r, item(&r, &dir), false);
    assert!(matches!(s.lines[0].outcome, Outcome::Quarantined), "{s:?}");
    assert!(!dir.exists() && mine.exists());

    // 磁盘上的大小写和规则不同，也能清。
    let lab = Lab::new(40);
    let task = lab
        .home("Workbuddy/2026-09-01/a.txt", "x")
        .parent()
        .unwrap()
        .to_path_buf();
    let r = lab.scan();
    let s = lab.clean(&r, item(&r, &task), false);
    assert!(matches!(s.lines[0].outcome, Outcome::Quarantined), "{s:?}");
}

#[test]
fn clones_and_hardlinks_are_not_counted_as_reclaimable() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b) = (dir.path().join("a"), dir.path().join("b"));
    fs::create_dir_all(&a).unwrap();
    fs::create_dir_all(&b).unwrap();
    let noise: Vec<u8> = (0..4u32 << 20)
        .map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8)
        .collect();
    fs::write(a.join("big"), &noise).unwrap();
    // 刚写完的文件，系统要落盘后才算得出独占大小。
    // SAFETY: sync 没有参数和前置条件。
    unsafe { libc::sync() };
    assert!(fsx::measure(&a).reclaim >= 4 << 20);
    assert!(
        Command::new("cp")
            .arg("-c")
            .arg(a.join("big"))
            .arg(b.join("big"))
            .status()
            .unwrap()
            .success()
    );
    // SAFETY: sync 没有参数和前置条件。
    unsafe { libc::sync() };
    let u = fsx::measure(&b);
    assert!(u.bytes >= 4 << 20, "{u:?}");
    assert!(u.reclaim < 1 << 20, "克隆不该算进可腾出的空间：{u:?}");

    let c = dir.path().join("c");
    fs::create_dir_all(&c).unwrap();
    fs::write(c.join("f"), &noise).unwrap();
    // 同样要等它落盘。
    fs::File::open(c.join("f")).unwrap().sync_all().unwrap();
    fs::hard_link(c.join("f"), dir.path().join("outside")).unwrap();
    assert!(fsx::measure(&c).reclaim < 1 << 20);
    fs::rename(dir.path().join("outside"), c.join("g")).unwrap();
    let u = fsx::measure(&c);
    assert!(u.reclaim >= 4 << 20 && u.bytes < 6 << 20, "{u:?}");
}

#[test]
fn growth_compares_with_a_day_ago() {
    let lab = Lab::new(10);
    lab.session("999999999999", "a.js");
    let r = lab.scan();
    let now = history::snapshot(&r);
    let mut old = now.clone();
    old.at -= 86400;
    old.free += 5 << 30;
    old.rules.values_mut().for_each(|v| *v = 0);
    history::append(&lab.env, &old).unwrap();
    let g = history::growth(&history::load(&lab.env), &now, &r).unwrap();
    assert_eq!(g.free_change, -(5 << 30));
    assert!(g.agents["claude"] > 0);

    // 上次没有的规则不算增长。
    old.rules.clear();
    assert!(history::growth(&[old], &now, &r).unwrap().agents.is_empty());
}

/// 造一个应用：`Applications/<名字>.app`，带编号。
fn app(lab: &Lab, name: &str, bundle: &str) -> PathBuf {
    let plist = format!(
        r#"<?xml version="1.0"?><plist version="1.0"><dict><key>CFBundleIdentifier</key><string>{bundle}</string><key>CFBundleName</key><string>{name}</string></dict></plist>"#
    );
    lab.home(&format!("Applications/{name}.app/Contents/Info.plist"), &plist);
    lab.home(&format!("Applications/{name}.app/Contents/MacOS/{name}"), "程序");
    lab.env.home.join(format!("Applications/{name}.app"))
}

/// 归自己的应用不该问密码。
fn no_grant(_: &[&apps::App]) -> Result<InUse, String> {
    panic!("不该问密码")
}

fn all_ids(a: &apps::App) -> Vec<String> {
    a.parts.iter().map(|p| p.id.clone()).collect()
}

#[test]
fn uninstalls_an_app_and_puts_it_back() {
    let lab = Lab::new(0);
    let path = app(&lab, "Foo", "com.example.foo");
    let data = lab.home("Library/Application Support/Foo/a.db", "数据");
    let cache = lab.home("Library/Caches/com.example.foo/x", "缓存");
    let boxed = lab.home("Library/Containers/com.example.foo/Data/y", "沙盒");
    let prefs = lab.home("Library/Preferences/com.example.foo.plist", "设置");
    // 名字相近的、别家的，都不能算进来。
    let others = [
        lab.home("Library/Application Support/Foo Pro/a", "别的应用"),
        lab.home("Library/Caches/com.example.foobar/x", "别的应用"),
        lab.home("Library/Application Support/Google/a", "共用"),
    ];
    let list = apps::list(&lab.env);
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].parts.len(), 5);
    let sum = apps::uninstall(
        &lab.env,
        &list,
        &all_ids(&list[0]),
        false,
        &InUse::none(),
        &mut no_grant,
        &mut |_| {},
    );
    assert!(sum.quarantined > 0 && sum.deleted == 0);
    for p in [&path, &data, &cache, &boxed, &prefs] {
        assert!(!p.exists(), "{}", p.display());
    }
    assert!(others.iter().all(|p| p.exists()));
    let held = quarantine::list(&lab.env);
    assert!(held.iter().all(|e| e.name == "Foo" && e.expires.is_none()));
    for e in &held {
        quarantine::restore(&lab.env, &e.id).unwrap();
    }
    for p in [&path, &data, &cache, &boxed, &prefs] {
        assert!(p.exists(), "{}", p.display());
    }
}

#[test]
fn uninstall_takes_only_what_is_checked() {
    let lab = Lab::new(0);
    let path = app(&lab, "Foo", "com.example.foo");
    let cache = lab.home("Library/Caches/com.example.foo/x", "缓存");
    let list = apps::list(&lab.env);
    let id = list[0]
        .parts
        .iter()
        .find(|p| p.kind == apps::Kind::Cache)
        .unwrap()
        .id
        .clone();
    let sum = apps::uninstall(
        &lab.env,
        &list,
        &[id, "编的".into()],
        true,
        &InUse::none(),
        &mut no_grant,
        &mut |_| {},
    );
    assert_eq!(sum.lines.len(), 1);
    assert!(path.exists() && !cache.exists());
    assert!(quarantine::list(&lab.env).is_empty(), "立刻删除不留在暂存区");
}

#[test]
fn uninstall_refuses_when_not_safe() {
    let lab = Lab::new(0);
    let path = app(&lab, "Foo", "com.example.foo");
    let data = lab.home("Library/Application Support/Foo/a.db", "数据");
    let list = apps::list(&lab.env);
    let ids = all_ids(&list[0]);
    let try_with = |u: &InUse| {
        let s = apps::uninstall(&lab.env, &list, &ids, false, u, &mut no_grant, &mut |_| {});
        assert!(matches!(s.lines[0].outcome, Outcome::Skipped(_)));
        assert!(path.exists() && data.exists());
    };
    // 正在运行
    let running = format!("{}/Contents/MacOS/Foo\n", path.display());
    try_with(&InUse::from_text("n/x\n", "", &running));
    // 查不到有什么在运行
    try_with(&InUse::from_text("", "", ""));
    // 设了以后别清
    keep::set(&lab.env, data.parent().unwrap(), true).unwrap();
    try_with(&InUse::none());
    keep::set(&lab.env, data.parent().unwrap(), false).unwrap();
    // 列出来以后，数据目录被换成了链接
    let dir = data.parent().unwrap();
    fs::rename(dir, lab.env.home.join("真的")).unwrap();
    symlink(lab.env.home.join("真的"), dir).unwrap();
    try_with(&InUse::none());
    assert!(lab.env.home.join("真的/a.db").exists());
}

#[test]
fn apps_that_are_not_listed_or_shared() {
    let lab = Lab::new(0);
    app(&lab, "Keynote", "com.apple.Keynote");
    app(&lab, "扫尾", "app.saowei.mac");
    app(&lab, "One", "com.example.same");
    app(&lab, "Two", "com.example.same");
    lab.home("Library/Caches/com.example.same/x", "共用");
    let link = lab.env.home.join("Applications/Link.app");
    symlink(lab.env.home.join("Applications/One.app"), &link).unwrap();
    let list = apps::list(&lab.env);
    let names: Vec<&str> = list.iter().map(|a| a.name.as_str()).collect();
    assert_eq!(names, ["One", "Two"]);
    assert!(list.iter().all(|a| a.parts.len() == 1), "两个应用共用的缓存不列");
}

#[test]
fn asks_once_for_apps_owned_by_someone_else() {
    let mut lab = Lab::new(0);
    let one = app(&lab, "One", "com.example.one");
    let two = app(&lab, "Two", "com.example.two");
    let list = apps::list(&lab.env);
    assert!(list.iter().all(|a| !a.admin));
    // 换一个用户来看，两个应用就都不归自己
    let me = lab.env.uid;
    lab.env.uid = me + 1;
    let list = apps::list(&lab.env);
    assert!(list.iter().all(|a| a.admin));
    let ids: Vec<String> = list.iter().flat_map(all_ids).collect();
    let run = |inuse: &InUse, grant: &mut apps::Grant| {
        apps::uninstall(&lab.env, &list, &ids, false, inuse, grant, &mut |_| {})
    };

    // 一起问一次；取消了就一个都不动
    let mut asked = Vec::new();
    let s = run(&InUse::none(), &mut |l| {
        asked.push(l.len());
        Err("取消".into())
    });
    assert_eq!(asked, [2]);
    assert!(
        s.lines
            .iter()
            .all(|l| matches!(&l.outcome, Outcome::Skipped(w) if w == "取消"))
    );
    // 说是成了，其实所有者没变：不动
    let s = run(&InUse::none(), &mut |_| Ok(InUse::none()));
    assert!(s.lines.iter().all(|l| matches!(l.outcome, Outcome::Failed(_))));
    // 正在运行的不问密码；输密码时才打开的，也不动
    let running = format!(
        "{}/Contents/MacOS/One\n{}/Contents/MacOS/Two\n",
        one.display(),
        two.display()
    );
    let busy = || InUse::from_text("n/x\n", "", &running);
    let s = run(&busy(), &mut no_grant);
    assert!(s.lines.iter().all(|l| matches!(l.outcome, Outcome::Skipped(_))));
    let s = run(&InUse::none(), &mut |_| Ok(busy()));
    assert!(s.lines.iter().all(|l| matches!(l.outcome, Outcome::Skipped(_))));
    assert!(one.exists() && two.exists());
}

#[test]
fn finds_data_kept_under_other_names() {
    let lab = Lab::new(0);
    let chrome = app(&lab, "Google Chrome", "com.google.Chrome");
    app(&lab, "Google Earth", "com.google.Earth");
    app(&lab, "Idea", "com.jetbrains.intellij");
    app(&lab, "Raw", "com.github.Electron");
    let talk = app(&lab, "DingTalk", "5ZSL2CJU2T.com.dingtalk.mac");
    // 应用里自带的组件：同一组的算，别家的不算
    let inner = |app: &str, at: &str, id: &str| {
        let plist =
            format!(r#"<plist version="1.0"><dict><key>CFBundleIdentifier</key><string>{id}</string></dict></plist>"#);
        lab.home(
            &format!("Applications/{app}.app/Contents/{at}/Contents/Info.plist"),
            &plist,
        );
    };
    inner("DingTalk", "Frameworks/Live.app", "5ZSL2CJU2T.com.dingtalk.mac.tblive");
    inner("DingTalk", "Frameworks/Meet.app", "5ZSL2CJU2T.com.dingtalk.meeting");
    inner("Google Chrome", "Frameworks/Updater.app", "com.google.GoogleUpdater");
    let ours = [
        lab.home("Library/Containers/5ZSL2CJU2T.com.dingtalk.mac.tblive/a", "x"),
        lab.home("Library/Caches/5ZSL2CJU2T.com.dingtalk.meeting/a", "x"),
        lab.home("Library/Application Support/DingTalkMac/a", "x"),
        lab.home("Library/Application Support/Google/Chrome/a", "x"),
        lab.home("Library/Caches/Google/Chrome/a", "x"),
        lab.home("Library/Application Support/Google/Earth/a", "x"),
        lab.home("Library/Application Support/JetBrains/IntelliJIdea2023.2/a", "x"),
        lab.home("Library/Application Support/Caches/idea-updater/a", "x"),
    ];
    let not_ours = [
        lab.home("Library/Caches/com.google.GoogleUpdater/a", "共用"),
        lab.home("Library/Application Support/Google/别的/a", "共用"),
        lab.home("Library/Application Support/dingtalkish/a", "别的"),
        lab.home("Library/Application Support/JetBrains/IntelliJIdeaPlugins/a", "别的"),
        lab.home("Library/Preferences/com.github.Electron.plist", "共用"),
    ];
    let list = apps::list(&lab.env);
    let owners = |p: &Path| {
        list.iter()
            .filter(|a| a.parts.iter().any(|x| p.starts_with(&x.path)))
            .count()
    };
    assert!(ours.iter().all(|p| owners(p) == 1), "{list:#?}");
    assert!(not_ours.iter().all(|p| owners(p) == 0), "{list:#?}");
    assert!(chrome.exists() && talk.exists());
}

#[test]
fn a_folder_holding_another_apps_data_is_left_out() {
    let lab = Lab::new(0);
    app(&lab, "Acme", "com.maker.acme");
    app(&lab, "Tool", "com.acme.Tool");
    lab.home("Library/Application Support/Acme/Tool/a", "Tool 的");
    let list = apps::list(&lab.env);
    let parts = |n: &str| list.iter().find(|a| a.name == n).unwrap().parts.len();
    assert_eq!((parts("Acme"), parts("Tool")), (1, 2));
}

/// 换语言不重新扫描，所以"为什么不能清"要两种语言都写好。
#[test]
fn reasons_come_in_both_languages() {
    let w = saowei_core::words!("有 {} 处", "{} places", 3);
    assert_eq!((w.zh.as_str(), w.en.as_str()), ("有 3 处", "3 places"));
    let lab = Lab::new(10);
    let r = lab.scan();
    for i in &r.items {
        if let Status::Protected(w) = &i.status {
            assert!(!w.zh.is_empty() && w.zh != w.en, "{w:?}");
        }
    }
    let json = serde_json::to_value(Status::Protected(w)).unwrap();
    assert_eq!(json["text"]["en"], "3 places");
}
