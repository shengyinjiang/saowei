//! 扫尾命令行。默认只看不删，真正动手要加 --yes。

use saowei_core::clean::{self, Options, Outcome};
use saowei_core::env::{Env, local_stamp};
use saowei_core::fsx::human;
use saowei_core::rules::RuleSet;
use saowei_core::scan::{self, Report};
use saowei_core::{auto, history, log, quarantine};
use std::process::ExitCode;

const HELP: &str = "扫尾：清理 AI Agent 留在 Mac 上的垃圾数据

用法：
  saowei scan [--all] [--json]        扫描，只看不删。--all 逐项列出
  saowei clean [选项]                 预览会清掉什么；加 --yes 才真正清理
      --agent <名称>                  只清一个 Agent，如 claude、codex
      --rule <规则>                   只清一条规则。\"要你看\"的内容必须这样指定
      --rescue                        先把里面的报告、视频等成果复制到 ~/扫尾存档
      --now                           \"放心清\"的内容不留 3 天，立刻删除
      --yes                           真正执行
  saowei stash                        查看暂存区
  saowei stash restore <编号>         放回原处
  saowei stash empty --yes            清空暂存区，不能恢复
  saowei log                          清理记录：哪天动了什么
  saowei auto                         定时任务用：删除到期内容，再清一遍\"放心清\"
  saowei growth                       和一天前比，各 Agent 多用了多少
  saowei rules [--md]                 列出全部清理规则
";

fn main() -> ExitCode {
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
    let mut f = Flags { on: vec![], agent: None, rule: None, rest: vec![] };
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if a.starts_with("--") && !allowed.contains(&a.as_str()) {
            return Err(format!("不认识的选项：{a}\n\n{HELP}"));
        }
        match a.as_str() {
            "--agent" => f.agent = Some(it.next().ok_or("--agent 后面要写名称")?.clone()),
            "--rule" => f.rule = Some(it.next().ok_or("--rule 后面要写规则")?.clone()),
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
        print!("{HELP}");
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
        "clean" => {
            let f = parse(rest, &["--agent", "--rule", "--rescue", "--now", "--yes"])?;
            do_clean(&Env::detect()?, &set, &f)?;
        }
        "stash" => do_stash(&Env::detect()?, &parse(rest, &["--yes"])?)?,
        "log" => {
            parse(rest, &[])?;
            let env = Env::detect()?;
            for r in log::load(&env) {
                let who = if r.auto { "自动" } else { "手动" };
                let from = r.from.first().map(|p| env.display(p)).unwrap_or_default();
                println!("{}  {who}  {}  {:>6}  {}  {from}", local_stamp(r.at), r.action.label(), human(r.bytes), r.name);
            }
        }
        "auto" => {
            parse(rest, &[])?;
            let env = Env::detect()?;
            let text = match auto::run(&env, &set)? {
                auto::Outcome::Unknown => "没查到哪些文件正在用，今天跳过。".to_owned(),
                auto::Outcome::TooMuch(n) => format!("今天有 {} 可以清，比平时多。请打开扫尾看一眼再清。", human(n)),
                auto::Outcome::Done { summary: s, expired } => {
                    format!("今天清了 {}，在暂存区放 3 天。到期删除，腾出了 {}。", human(s.stashed), human(expired))
                }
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
                None => println!("已记下现在的占用。隔一段时间再运行一次，就能看到变化。"),
                Some(g) => {
                    println!("和 {} 比，磁盘可用空间{}", local_stamp(g.since), change(g.free_change, "多了", "少了"));
                    let mut rows: Vec<_> = g.agents.iter().filter(|(_, v)| v.abs() > 1 << 20).collect();
                    rows.sort_by_key(|(_, v)| -**v);
                    for (id, v) in rows {
                        let name = report.agents.iter().find(|a| &a.id == id).map_or(id.as_str(), |a| &a.name);
                        println!("  {name}：{}", change(*v, "多了", "少了"));
                    }
                }
            }
        }
        "rules" => {
            let f = parse(rest, &["--md"])?;
            if f.has("--md") {
                print!("{}", set.to_markdown());
            } else {
                for r in &set.rules {
                    println!("{}  {}  {}（{}）", r.level.label(), r.id, r.name, r.condition());
                }
            }
        }
        "help" | "--help" | "-h" => print!("{HELP}"),
        other => return Err(format!("不认识的命令：{other}\n\n{HELP}")),
    }
    Ok(())
}

fn change(v: i64, up: &str, down: &str) -> String {
    format!("{} {}", if v >= 0 { up } else { down }, human(v.unsigned_abs()))
}

fn print_report(r: &Report, all: bool) {
    if r.inuse_unknown {
        println!("注意：没查到哪些文件正在用，这次所有内容都按\"在用\"处理。\n");
    }
    println!("磁盘可用 {}，共 {}", human(r.disk_free), human(r.disk_total));
    println!(
        "Agent 数据共 {}，现在可以放心清 {}\n",
        human(r.sum(|_| true, |i| i.bytes)),
        human(r.sum(|i| i.preselect, |i| i.reclaim))
    );
    for a in &r.agents {
        let total = r.total(&a.id);
        if total == 0 {
            continue;
        }
        println!("{}  {}", a.name, human(total));
        for rule in r.rules.iter().filter(|x| x.agent == a.id) {
            let items: Vec<_> = r.items.iter().filter(|i| i.rule == rule.id).collect();
            if items.is_empty() {
                continue;
            }
            let bytes: u64 = items.iter().map(|i| i.bytes).sum();
            let ready: Vec<_> = items.iter().filter(|i| i.status.cleanable()).collect();
            let can: u64 = ready.iter().map(|i| i.reclaim).sum();
            println!(
                "  [{}] {}：{}，{} 项，可清 {} 项 {}  ({})",
                rule.level.label(),
                rule.name,
                human(bytes),
                items.len(),
                ready.len(),
                human(can),
                rule.id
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
        set.rule(id).ok_or_else(|| format!("没有这条规则：{id}。用 saowei rules 查看全部。"))?;
    }
    if let Some(id) = &f.agent
        && !set.agents.iter().any(|a| &a.id == id)
    {
        return Err(format!("没有这个 Agent：{id}"));
    }
    let report = scan::run(env, set);
    let picked: Vec<_> = report
        .items
        .iter()
        .filter(|i| f.agent.as_deref().is_none_or(|a| report.agent_of(i) == a))
        .filter(|i| match &f.rule {
            Some(id) => &i.rule == id && i.status.cleanable(),
            None => i.preselect,
        })
        .collect();
    if picked.is_empty() {
        println!("现在没有可以清的内容。");
        return Ok(());
    }
    if !f.has("--yes") {
        for i in &picked {
            println!("{:>6}  {}  {}", human(i.reclaim), if i.quarantine { "移到暂存区" } else { "暂存 3 天" }, i.shown);
        }
        println!(
            "\n共 {} 项，{}。这是预览，什么都没删；加 --yes 才真正清理。",
            picked.len(),
            human(picked.iter().map(|i| i.reclaim).sum())
        );
        return Ok(());
    }
    let ids: Vec<String> = picked.iter().map(|i| i.id.clone()).collect();
    let _lock = auto::lock(env)?;
    let opts = Options { rescue: f.has("--rescue"), now: f.has("--now"), auto: false };
    let s = clean::run(env, &report, &ids, &opts);
    for l in &s.lines {
        match &l.outcome {
            Outcome::Skipped(w) => println!("跳过  {}：{w}", l.shown),
            Outcome::Failed(w) => println!("失败  {}：{w}", l.shown),
            _ => {}
        }
    }
    println!("已删除 {}，暂存 3 天 {}，移到暂存区 {}。", human(s.deleted), human(s.stashed), human(s.quarantined));
    if let Some(a) = &s.archive {
        println!("存出 {} 个成果，在 {}", s.rescued, a.display());
    }
    println!("磁盘可用：{} → {}", human(s.free_before), human(s.free_after));
    Ok(())
}

fn do_stash(env: &Env, f: &Flags) -> Result<(), String> {
    let _lock = auto::lock(env)?;
    let list = quarantine::list(env);
    match f.rest.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [] => {
            if list.is_empty() {
                println!("暂存区是空的。");
            }
            for e in &list {
                println!("{}  {:>6}  {}  {}  {}", e.id, human(e.bytes), local_stamp(e.at), e.name, env.display(&e.from[0]));
            }
        }
        ["restore", id] => {
            for p in quarantine::restore(env, id)? {
                println!("已放回 {}", env.display(&p));
            }
        }
        ["empty"] if !f.has("--yes") => {
            println!("会彻底删除 {} 项，{}，不能恢复。确定就加 --yes。", list.len(), human(list.iter().map(|e| e.bytes).sum()));
        }
        ["empty"] => {
            let mut freed = 0;
            for e in &list {
                freed += quarantine::purge(env, &e.id)?;
            }
            println!("已清空，{}。", human(freed));
        }
        _ => return Err(HELP.into()),
    }
    Ok(())
}
