//! 扫尾命令行。默认只看不删，真正动手要加 --yes。

use saowei_core::clean::{self, Options, Outcome};
use saowei_core::env::{Env, local_stamp};
use saowei_core::fsx::human;
use saowei_core::i18n::{self, pick};
use saowei_core::rules::{Kind, RuleSet};
use saowei_core::scan::{self, Report};
use saowei_core::{advise, auto, history, log, quarantine, tr};
use std::io::IsTerminal;
use std::path::Path;
use std::process::ExitCode;

const HELP_ZH: &str = "扫尾：清理 AI Agent 留在 Mac 上的垃圾数据

用法：
  saowei scan [--all] [--json]        扫描，只看不删。--all 逐项列出
  saowei clean [选项]                 预览会清掉什么；加 --yes 才真正清理
      --agent <名称>                  只清一个 Agent，如 claude、codex
      --rule <规则>                   只清一条规则。\"要你看\"的内容必须这样指定
      --rescue                        先把里面的报告、视频等成果复制到 ~/扫尾存档
      --now                           \"放心清\"的内容不留 3 天，立刻删除
      --yes                           真正执行
  saowei stash                        查看暂存区
  saowei stash restore <编号> [文件夹]  放回原处；写了文件夹就另存到那里
  saowei stash empty --yes            清空暂存区，不能恢复
  saowei log                          清理记录：哪天动了什么
  saowei auto                         定时任务用：删除到期内容，再清一遍\"放心清\"
  saowei growth                       和一天前比，各 Agent 多用了多少
  saowei rules [--md]                 列出全部清理规则
  saowei advise                       给 Agent 看的清单，只读
  saowei skill                        给 Agent 的说明书（技能）
  saowei lang [system|zh|en]          查看或设置语言。system 是跟随系统

真正清理（--yes）只能由你在终端里运行，Agent 和脚本运行会被拒绝。
";

const HELP_EN: &str = "Saowei: clean up what AI agents leave behind on your Mac

Usage:
  saowei scan [--all] [--json]        Scan only, change nothing. --all lists every item
  saowei clean [options]              Preview what would be cleaned. Add --yes to clean
      --agent <name>                  Only one agent, such as claude or codex
      --rule <rule>                   Only one rule. Review items must be named this way
      --rescue                        First copy reports, videos and other work to ~/Saowei Archive
      --now                           Delete Safe items now instead of holding them 3 days
      --yes                           Really do it
  saowei stash                        Show the holding area
  saowei stash restore <id> [folder]  Put an item back, or save it to a folder
  saowei stash empty --yes            Empty the holding area. Can't be undone
  saowei log                          Cleaning log: what was touched and when
  saowei auto                         For the schedule: delete expired items, then clean Safe items
  saowei growth                       What each agent added since a day ago
  saowei rules [--md]                 List every cleaning rule
  saowei advise                       A read-only list for agents
  saowei skill                        The skill that tells agents how to use it
  saowei lang [system|zh|en]          Show or set the language. system follows macOS

Cleaning for real (--yes) only works when you run it in a terminal, not from agents or scripts.
";

fn help() -> &'static str {
    pick(HELP_ZH, HELP_EN)
}

fn main() -> ExitCode {
    i18n::init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

struct Flags {
    on: Vec<String>,
    agent: Option<String>,
    rule: Option<String>,
    rest: Vec<String>,
}

fn parse(args: &[String], allowed: &[&str]) -> Result<Flags, String> {
    let mut f = Flags {
        on: vec![],
        agent: None,
        rule: None,
        rest: vec![],
    };
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if a.starts_with("--") && !allowed.contains(&a.as_str()) {
            return Err(tr!("不认识的选项：{a}\n\n{}", "Unknown option: {a}\n\n{}", help()));
        }
        match a.as_str() {
            "--agent" => {
                f.agent = Some(
                    it.next()
                        .ok_or(tr!("--agent 后面要写名称", "--agent needs a name"))?
                        .clone(),
                )
            }
            "--rule" => {
                f.rule = Some(
                    it.next()
                        .ok_or(tr!("--rule 后面要写规则", "--rule needs a rule"))?
                        .clone(),
                )
            }
            s if s.starts_with("--") => f.on.push(s.to_owned()),
            s => f.rest.push(s.to_owned()),
        }
    }
    Ok(f)
}

impl Flags {
    fn has(&self, s: &str) -> bool {
        self.on.iter().any(|x| x == s)
    }
}

fn run(args: &[String]) -> Result<(), String> {
    let Some((cmd, rest)) = args.split_first() else {
        print!("{}", help());
        return Ok(());
    };
    let set = RuleSet::builtin();
    match cmd.as_str() {
        "scan" => {
            let f = parse(rest, &["--all", "--json"])?;
            let env = Env::detect()?;
            let report = scan::run(&env, &set);
            let _ = history::append(&env, &history::snapshot(&report));
            if f.has("--json") {
                println!("{}", serde_json::to_string(&report).map_err(|e| e.to_string())?);
            } else {
                print_report(&report, f.has("--all"));
            }
        }
        "advise" => {
            parse(rest, &[])?;
            let list = advise::summary(&scan::run(&Env::detect()?, &set));
            println!("{}", serde_json::to_string_pretty(&list).map_err(|e| e.to_string())?);
        }
        "skill" => {
            parse(rest, &[])?;
            let bin = std::env::current_exe().map_err(|e| e.to_string())?;
            print!("{}", advise::skill(&bin));
        }
        "clean" => {
            let f = parse(rest, &["--agent", "--rule", "--rescue", "--now", "--yes"])?;
            do_clean(&Env::detect()?, &set, &f)?;
        }
        "stash" => do_stash(&Env::detect()?, &set, &parse(rest, &["--yes"])?)?,
        "log" => {
            parse(rest, &[])?;
            let env = Env::detect()?;
            for r in log::load(&env) {
                let who = if r.auto {
                    pick("自动", "auto")
                } else {
                    pick("手动", "manual")
                };
                let from = r.from.first().map(|p| env.display(p)).unwrap_or_default();
                let name = set.rule(&r.rule).map_or(r.name.as_str(), |x| x.title());
                println!(
                    "{}  {who}  {}  {:>6}  {name}  {from}",
                    local_stamp(r.at),
                    r.action.label(),
                    human(r.bytes)
                );
            }
        }
        "auto" => {
            parse(rest, &[])?;
            let env = Env::detect()?;
            if !auto::turned_on(&env) {
                return Err(tr!(
                    "每天自动清理没有打开。请先在扫尾里打开。",
                    "Daily cleaning is off. Turn it on in Saowei first."
                ));
            }
            let text = match auto::run(&env, &set)? {
                auto::Outcome::Unknown => tr!(
                    "没查到哪些文件正在用，今天跳过。",
                    "Couldn't tell which files are in use, so today's cleaning was skipped."
                ),
                auto::Outcome::TooMuch(n) => tr!(
                    "今天有 {} 可以清，比平时多。请打开扫尾看一眼再清。",
                    "{} can be cleaned today, more than usual. Open Saowei and take a look first.",
                    human(n)
                ),
                auto::Outcome::Done { summary: s, expired } => tr!(
                    "今天清了 {}，在暂存区放 3 天。到期删除，腾出了 {}。",
                    "Cleaned {} today and holding it for 3 days. Expired items freed {}.",
                    human(s.stashed),
                    human(expired)
                ),
            };
            println!("{text}");
            auto::notify(&text);
        }
        "growth" => {
            let env = Env::detect()?;
            let past = history::load(&env);
            let report = scan::run(&env, &set);
            let now = history::snapshot(&report);
            let _ = history::append(&env, &now);
            match history::growth(&past, &now, &report) {
                None => println!(
                    "{}",
                    tr!(
                        "已记下现在的占用。隔一段时间再运行一次，就能看到变化。",
                        "Recorded the current usage. Run this again later to see the change."
                    )
                ),
                Some(g) => {
                    let (since, free) = (local_stamp(g.since), change(g.free_change));
                    println!(
                        "{}",
                        tr!(
                            "和 {since} 比，磁盘可用空间{free}",
                            "Compared with {since}, free disk space is {free}"
                        )
                    );
                    let mut rows: Vec<_> = g.agents.iter().filter(|(_, v)| v.abs() > 1 << 20).collect();
                    rows.sort_by_key(|(_, v)| -**v);
                    for (id, v) in rows {
                        let name = report
                            .agents
                            .iter()
                            .find(|a| &a.id == id)
                            .map_or(id.as_str(), |a| a.title());
                        println!("  {name}{}{}", pick("：", ": "), change(*v));
                    }
                }
            }
        }
        "lang" => match parse(rest, &[])?.rest.first() {
            None => println!("{}", i18n::choice()),
            Some(lang) => {
                i18n::set_choice(lang)?;
                println!("{}", tr!("语言已设为：{lang}", "Language set to: {lang}"));
            }
        },
        "rules" => {
            let f = parse(rest, &["--md"])?;
            if f.has("--md") {
                print!("{}", set.to_markdown());
            } else {
                for r in &set.rules {
                    println!("{}  {}  {} ({})", r.level.label(), r.id, r.title(), r.condition());
                }
            }
        }
        "help" | "--help" | "-h" => print!("{}", help()),
        other => {
            return Err(tr!(
                "不认识的命令：{other}\n\n{}",
                "Unknown command: {other}\n\n{}",
                help()
            ));
        }
    }
    Ok(())
}

/// 真正清理要有人在终端前。Agent 和脚本运行命令时没有终端，会在这里停下。
/// 这只挡误操作：能随意运行命令的程序，总有别的办法删文件。
fn need_person() -> Result<(), String> {
    if std::io::stdin().is_terminal() {
        return Ok(());
    }
    Err(tr!(
        "真正清理要由用户自己来：打开扫尾点清理，或在终端里运行这条命令。Agent 只能查看和给建议。",
        "Cleaning is up to the user: click Clean in Saowei, or run this command in a terminal. Agents can only look and suggest."
    ))
}

fn change(v: i64) -> String {
    let n = human(v.unsigned_abs());
    if v >= 0 {
        tr!("多了 {n}", "{n} more")
    } else {
        tr!("少了 {n}", "{n} less")
    }
}

fn print_report(r: &Report, all: bool) {
    if !r.blocked.is_empty() {
        let list: Vec<&str> = r.blocked.iter().map(|b| b.shown.as_str()).collect();
        println!(
            "{}\n",
            tr!(
                "注意：这些位置没有权限，没扫到：{}",
                "Note: these places couldn't be read and were not scanned: {}",
                list.join(pick("、", ", "))
            )
        );
    }
    if r.inuse_unknown {
        println!(
            "{}\n",
            tr!(
                "注意：没查到哪些文件正在用，这次所有内容都按\"在用\"处理。",
                "Note: couldn't tell which files are in use, so everything is treated as in use this time."
            )
        );
    }
    let (free, total) = (human(r.disk_free), human(r.disk_total));
    println!("{}", tr!("磁盘可用 {free}，共 {total}", "{free} free of {total}"));
    let (data, safe) = (
        human(r.sum(|_| true, |i| i.bytes)),
        human(r.sum(|i| i.preselect, |i| i.reclaim)),
    );
    println!(
        "{}\n",
        tr!(
            "Agent 数据共 {data}，现在可以放心清 {safe}",
            "Agents hold {data}. {safe} is safe to clean now"
        )
    );
    for a in &r.agents {
        let total = r.total(&a.id);
        if total == 0 {
            continue;
        }
        println!("{}  {}", a.title(), human(total));
        for rule in r.rules.iter().filter(|x| x.agent == a.id) {
            let items: Vec<_> = r.items.iter().filter(|i| i.rule == rule.id).collect();
            if items.is_empty() {
                continue;
            }
            let bytes = human(items.iter().map(|i| i.bytes).sum());
            let ready: Vec<_> = items.iter().filter(|i| i.status.idle()).collect();
            let can = human(ready.iter().map(|i| i.reclaim).sum());
            let (level, name, n, m, id) = (rule.level.label(), rule.title(), items.len(), ready.len(), &rule.id);
            println!(
                "{}",
                tr!(
                    "  [{level}] {name}：{bytes}，{n} 项，可清 {m} 项 {can}  ({id})",
                    "  [{level}] {name}: {bytes} in {n} items, {m} cleanable, {can}  ({id})"
                )
            );
            if all {
                for i in items {
                    println!("      {:>6}  {}  {}", human(i.bytes), i.status.label(), i.shown);
                }
            }
        }
        println!();
    }
}

fn do_clean(env: &Env, set: &RuleSet, f: &Flags) -> Result<(), String> {
    if let Some(id) = &f.rule {
        set.rule(id).ok_or_else(|| {
            tr!(
                "没有这条规则：{id}。用 saowei rules 查看全部。",
                "No such rule: {id}. Run saowei rules to list them."
            )
        })?;
    }
    if let Some(id) = &f.agent
        && !set.agents.iter().any(|a| &a.id == id)
    {
        return Err(tr!("没有这个 Agent：{id}", "No such agent: {id}"));
    }
    let report = scan::run(env, set);
    let picked: Vec<_> = report
        .items
        .iter()
        .filter(|i| f.agent.as_deref().is_none_or(|a| report.agent_of(i) == a))
        .filter(|i| match &f.rule {
            Some(id) => &i.rule == id && i.status.idle(),
            None => i.preselect,
        })
        .collect();
    if picked.is_empty() {
        println!("{}", tr!("现在没有可以清的内容。", "Nothing can be cleaned right now."));
        return Ok(());
    }
    if !f.has("--yes") {
        for i in &picked {
            let how = if report.rule_of(i).kind == Kind::Worktree {
                pick("移除，分支保留", "remove, keep branch")
            } else if i.quarantine {
                pick("移到暂存区", "hold until emptied")
            } else {
                pick("暂存 3 天", "hold 3 days")
            };
            println!("{:>6}  {how}  {}", human(i.reclaim), i.shown);
        }
        let (n, total) = (picked.len(), human(picked.iter().map(|i| i.reclaim).sum()));
        println!(
            "\n{}",
            tr!(
                "共 {n} 项，{total}。这是预览，什么都没删；加 --yes 才真正清理。",
                "{n} items, {total}. This is a preview and nothing was removed. Add --yes to clean."
            )
        );
        return Ok(());
    }
    need_person()?;
    let ids: Vec<String> = picked.iter().map(|i| i.id.clone()).collect();
    let _lock = auto::lock(env)?;
    let opts = Options {
        rescue: f.has("--rescue"),
        now: f.has("--now"),
        auto: false,
    };
    let s = clean::run(env, &report, &ids, &opts);
    for l in &s.lines {
        match &l.outcome {
            Outcome::Skipped(w) => println!("{}  {}{}{w}", pick("跳过", "Skipped"), l.shown, pick("：", ": ")),
            Outcome::Failed(w) => println!("{}  {}{}{w}", pick("失败", "Failed"), l.shown, pick("：", ": ")),
            _ => {}
        }
    }
    let (d, h, q) = (human(s.deleted), human(s.stashed), human(s.quarantined));
    println!(
        "{}",
        tr!(
            "已删除 {d}，暂存 3 天 {h}，移到暂存区 {q}。",
            "Deleted {d}. Holding {h} for 3 days and {q} until you empty it."
        )
    );
    if let Some(a) = &s.archive {
        let (n, dir) = (s.rescued, a.display());
        println!(
            "{}",
            tr!("存出 {n} 个成果，在 {dir}", "Saved {n} files of your work to {dir}")
        );
    }
    let (before, after) = (human(s.free_before), human(s.free_after));
    println!(
        "{}",
        tr!("磁盘可用：{before} → {after}", "Free disk space: {before} → {after}")
    );
    Ok(())
}

fn do_stash(env: &Env, set: &RuleSet, f: &Flags) -> Result<(), String> {
    let _lock = auto::lock(env)?;
    let list = quarantine::list(env);
    match f.rest.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [] => {
            if list.is_empty() {
                println!("{}", tr!("暂存区是空的。", "The holding area is empty."));
            }
            for e in &list {
                let name = set.rule(&e.rule).map_or(e.name.as_str(), |r| r.title());
                println!(
                    "{}  {:>6}  {}  {name}  {}",
                    e.id,
                    human(e.bytes),
                    local_stamp(e.at),
                    env.display(&e.from[0])
                );
            }
        }
        ["restore", id, dir] => {
            for p in quarantine::restore_to(env, id, Path::new(dir))? {
                println!("{}  {}", pick("已另存到", "Saved to"), p.display());
            }
        }
        ["restore", id] => {
            for p in quarantine::restore(env, id)? {
                println!("{}", tr!("已放回 {}", "Put back {}", env.display(&p)));
            }
        }
        ["empty"] if !f.has("--yes") => {
            let (n, total) = (list.len(), human(list.iter().map(|e| e.bytes).sum()));
            println!(
                "{}",
                tr!(
                    "会彻底删除 {n} 项，{total}，不能恢复。确定就加 --yes。",
                    "This deletes {n} items, {total}, for good. Add --yes if you're sure."
                )
            );
        }
        ["empty"] => {
            need_person()?;
            let mut freed = 0;
            for e in &list {
                freed += quarantine::purge(env, &e.id)?;
            }
            println!("{}", tr!("已清空，{}。", "Emptied, {}.", human(freed)));
        }
        _ => return Err(help().into()),
    }
    Ok(())
}
