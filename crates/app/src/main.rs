//! 扫尾桌面应用：系统自带的网页视图显示界面，内核负责全部文件操作。
//! 界面只能传条目编号，不能传路径；路径只从最近一次扫描结果里取。

use muda::{AboutMetadata, Menu, PredefinedMenuItem, Submenu};
use saowei_core::clean::{self, Options, Outcome};
use saowei_core::i18n::pick;
use saowei_core::rules::RuleSet;
use saowei_core::scan::{self, Report};
use saowei_core::{Env, advise, auto, history, log, quarantine};
use serde::Deserialize;
use serde_json::{Value, json};
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::platform::macos::WindowBuilderExtMacOS;
use tao::window::WindowBuilder;
use wry::WebViewBuilder;

#[derive(Debug, Deserialize)]
#[serde(tag = "cmd", rename_all = "lowercase")]
enum Request {
    Scan,
    Clean { ids: Vec<String>, rescue: bool, now: bool },
    Stash,
    Restore { ids: Vec<String> },
    Purge { ids: Vec<String> },
    Reveal { id: String },
    Auto { on: bool },
    Lang { value: String },
    Skill,
    Drag,
}

fn page() -> String {
    include_str!("../ui/index.html")
        .replace("/*STYLE*/", include_str!("../ui/style.css"))
        .replace(
            "/*SCRIPT*/",
            concat!(include_str!("../ui/icons.js"), include_str!("../ui/app.js")),
        )
}

fn main() {
    saowei_core::i18n::init();
    if is_demo() && std::env::args().any(|a| a == "--stdio") {
        return stdio();
    }
    let events = EventLoopBuilder::<Value>::with_user_event().build();
    let proxy = events.create_proxy();
    let drag = events.create_proxy();
    let (tx, rx) = mpsc::channel::<Request>();

    // 所有文件操作排队在一个线程里做，界面不会卡，也不会同时清理两次。
    std::thread::spawn(move || {
        let mut worker = Worker {
            set: RuleSet::builtin(),
            report: None,
            archive: None,
        };
        for req in rx {
            for reply in worker.handle(req) {
                if proxy.send_event(reply).is_err() {
                    return;
                }
            }
        }
    });

    let menu = build_menu();
    menu.init_for_nsapp();

    let window = WindowBuilder::new()
        .with_title(pick("扫尾", "Saowei"))
        .with_title_hidden(true)
        .with_titlebar_transparent(true)
        .with_fullsize_content_view(true)
        .with_inner_size(LogicalSize::new(900.0, 640.0))
        .with_min_inner_size(LogicalSize::new(720.0, 520.0))
        .build(&events)
        .expect("窗口打不开");

    let webview = WebViewBuilder::new()
        .with_html(page())
        .with_initialization_script(format!(
            "window.LANG = '{}'; window.LANG_CHOICE = '{}';",
            pick("zh", "en"),
            saowei_core::i18n::choice(),
        ))
        .with_ipc_handler(move |msg| {
            match serde_json::from_str::<Request>(msg.body()) {
                // 拖动窗口要马上响应，不排队。
                Ok(Request::Drag) => drop(drag.send_event(json!({"type": "drag"}))),
                Ok(req) => drop(tx.send(req)),
                Err(_) => {}
            }
        })
        // 界面全在程序里，不打开任何外部网页。
        .with_navigation_handler(|url| url.starts_with("about:") || url.starts_with("data:"))
        .build(&window)
        .expect("界面打不开");

    events.run(move |event, _, flow| {
        *flow = ControlFlow::Wait;
        let _keep = &menu;
        match event {
            Event::UserEvent(reply) if reply["type"] == "drag" => {
                let _ = window.drag_window();
            }
            Event::UserEvent(reply) => {
                let _ = webview.evaluate_script(&format!("saowei.receive({reply})"));
            }
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => *flow = ControlFlow::Exit,
            _ => {}
        }
    });
}

/// 测试用，只在演示数据下可用：从标准输入逐行读请求，逐行输出回应，不开窗口。
fn stdio() {
    let mut worker = Worker {
        set: RuleSet::builtin(),
        report: None,
        archive: None,
    };
    for line in std::io::stdin().lines().map_while(Result::ok) {
        let replies = match serde_json::from_str::<Request>(&line) {
            Ok(req) => worker.handle(req),
            Err(e) => vec![error(e.to_string())],
        };
        println!("{}", Value::from(replies));
    }
}

/// "关于"窗口：图标、名称、版本、发布日期。
fn about() -> AboutMetadata {
    let mut lines = Vec::new();
    // 发布日期由打包脚本传进来，形如 2026-12-25。自己编译时没有，就不显示。
    if let Some([y, m, d]) = option_env!("SAOWEI_RELEASED")
        .map(|s| s.split('-').collect::<Vec<_>>())
        .as_deref()
    {
        let (m, d) = (m.trim_start_matches('0'), d.trim_start_matches('0'));
        lines.push(saowei_core::tr!(
            "发布于 {y}年{m}月{d}日",
            "Released {y}-{m:0>2}-{d:0>2}"
        ));
    }
    lines.push("© 2026 shengyinjiang".to_owned());
    AboutMetadata {
        name: Some(pick("扫尾", "Saowei").into()),
        version: Some(env!("CARGO_PKG_VERSION").into()),
        // 留空，不然版本号后面会再括一遍同样的数字
        short_version: Some(String::new()),
        copyright: Some(lines.join("\n")),
        ..Default::default()
    }
}

fn build_menu() -> Menu {
    let menu = Menu::new();
    let app = Submenu::new(pick("扫尾", "Saowei"), true);
    let _ = app.append_items(&[
        &PredefinedMenuItem::about(Some(pick("关于扫尾", "About Saowei")), Some(about())),
        &PredefinedMenuItem::separator(),
        &PredefinedMenuItem::hide(Some(pick("隐藏扫尾", "Hide Saowei"))),
        &PredefinedMenuItem::hide_others(Some(pick("隐藏其他", "Hide Others"))),
        &PredefinedMenuItem::separator(),
        &PredefinedMenuItem::quit(Some(pick("退出扫尾", "Quit Saowei"))),
    ]);
    let edit = Submenu::new(pick("编辑", "Edit"), true);
    let _ = edit.append_items(&[
        &PredefinedMenuItem::copy(Some(pick("复制", "Copy"))),
        &PredefinedMenuItem::select_all(Some(pick("全选", "Select All"))),
    ]);
    let window = Submenu::new(pick("窗口", "Window"), true);
    let _ = window.append_items(&[
        &PredefinedMenuItem::minimize(Some(pick("最小化", "Minimize"))),
        &PredefinedMenuItem::close_window(Some(pick("关闭窗口", "Close Window"))),
    ]);
    let _ = menu.append_items(&[&app, &edit, &window]);
    menu
}

struct Worker {
    set: RuleSet,
    report: Option<Report>,
    archive: Option<PathBuf>,
}

impl Worker {
    fn handle(&mut self, req: Request) -> Vec<Value> {
        // 每次都重新取时间，窗口开很久也不会用旧时间判断。
        let env = match Env::detect() {
            Ok(e) => e,
            Err(e) => return vec![error(e)],
        };
        match req {
            Request::Scan => {
                if let Ok(_lock) = auto::lock(&env) {
                    quarantine::purge_expired(&env);
                }
                let report = scan::run(&env, &self.set);
                let now = history::snapshot(&report);
                let growth = history::growth(&history::load(&env), &now, &report);
                let _ = history::append(&env, &now);
                let out = vec![
                    json!({"type": "report", "data": report, "growth": growth, "icons": icons(&self.set), "demo": is_demo()}),
                    stash(&env, &self.set),
                ];
                self.report = Some(report);
                out
            }
            Request::Clean { ids, rescue, now } => {
                let Some(report) = &mut self.report else {
                    return vec![error(saowei_core::tr!("请先扫描", "Scan first"))];
                };
                let _lock = match auto::lock(&env) {
                    Ok(l) => l,
                    Err(e) => return vec![error(e)],
                };
                let sum = clean::run(
                    &env,
                    report,
                    &ids,
                    &Options {
                        rescue,
                        now,
                        auto: false,
                    },
                );
                let gone = |id: &str| {
                    sum.lines.iter().any(|l| {
                        l.id == id && matches!(l.outcome, Outcome::Deleted | Outcome::Stashed | Outcome::Quarantined)
                    })
                };
                report.items.retain(|i| !gone(&i.id));
                report.disk_free = sum.free_after;
                self.archive.clone_from(&sum.archive);
                vec![
                    json!({"type": "report", "data": report, "demo": is_demo()}),
                    stash(&env, &self.set),
                    json!({"type": "cleaned", "data": sum}),
                ]
            }
            Request::Stash => vec![stash(&env, &self.set)],
            Request::Lang { value } => match saowei_core::i18n::set_choice(&value) {
                Ok(()) => vec![json!({"type": "lang", "lang": pick("zh", "en"), "choice": value})],
                Err(e) => vec![error(e)],
            },
            Request::Drag => vec![],
            Request::Skill => vec![match copy_skill() {
                Ok(()) => notice(saowei_core::tr!(
                    "已复制，去粘贴给 Agent",
                    "Copied. Paste it to your agent"
                )),
                Err(e) => error(e),
            }],
            Request::Auto { on } => {
                let done = match program() {
                    Some(p) if on => auto::enable(&env, &p),
                    None if on => Err(saowei_core::tr!(
                        "找不到命令行程序，请用打包好的扫尾打开",
                        "Can't find the command-line tool. Open the packaged Saowei app instead."
                    )),
                    _ => auto::disable(&env),
                };
                let last = match done {
                    Ok(()) if on => notice(saowei_core::tr!(
                        "已打开，每天 12:30 自动清理",
                        "On. Cleans every day at 12:30"
                    )),
                    Ok(()) => notice(saowei_core::tr!("已关闭自动清理", "Daily cleaning is off")),
                    Err(e) => error(e),
                };
                vec![stash(&env, &self.set), last]
            }
            Request::Restore { ids } => {
                let _lock = match auto::lock(&env) {
                    Ok(l) => l,
                    Err(e) => return vec![error(e)],
                };
                let mut errors: Vec<String> = ids
                    .iter()
                    .filter_map(|id| quarantine::restore(&env, id).err())
                    .collect();
                let last = match errors.pop() {
                    None => notice(saowei_core::tr!("已放回 {} 项", "Put back {} items", ids.len())),
                    Some(e) => error(saowei_core::tr!(
                        "{} 项没放回：{e}",
                        "{} items not put back: {e}",
                        errors.len() + 1
                    )),
                };
                vec![stash(&env, &self.set), last]
            }
            Request::Purge { ids } => {
                let _lock = match auto::lock(&env) {
                    Ok(l) => l,
                    Err(e) => return vec![error(e)],
                };
                let mut errors = Vec::new();
                for id in &ids {
                    if let Err(e) = quarantine::purge(&env, id) {
                        errors.push(e);
                    }
                }
                let free = saowei_core::env::disk_space(&env.home).map_or(0, |d| d.0);
                let last = match errors.first() {
                    Some(e) => error(saowei_core::tr!(
                        "{} 项没删掉：{e}",
                        "{} items not deleted: {e}",
                        errors.len()
                    )),
                    None => notice(saowei_core::tr!(
                        "已彻底删除 {} 项",
                        "Deleted {} items for good",
                        ids.len()
                    )),
                };
                vec![stash(&env, &self.set), json!({"type": "disk", "free": free}), last]
            }
            Request::Reveal { id } => {
                let path = if id == "archive" {
                    self.archive.clone()
                } else {
                    self.report
                        .as_ref()
                        .and_then(|r| r.items.iter().find(|i| i.id == id))
                        .map(|i| i.path.clone())
                };
                if let Some(p) = path {
                    let _ = Command::new("/usr/bin/open").arg("-R").arg(p).status();
                }
                vec![]
            }
        }
    }
}

/// 只有编辑器插件、没有单独应用的 Agent，读不到应用图标，用自带的官方图标。
const PLUGIN_ICONS: [(&str, &str); 1] = [("lingma", include_str!("../ui/agents/lingma.svg"))];

/// 用应用自己的图标，读不到就由界面画一个简单的。
fn icons(set: &RuleSet) -> Value {
    let mut out = serde_json::Map::new();
    for (id, svg) in PLUGIN_ICONS {
        let src = format!("data:image/svg+xml;base64,{}", base64(svg.as_bytes()));
        out.insert(id.into(), src.into());
    }
    for a in &set.agents {
        if let Some(app) = &a.app
            && let Some(png) = icon_png(&PathBuf::from("/Applications").join(app))
        {
            out.insert(a.id.clone(), format!("data:image/png;base64,{}", base64(&png)).into());
        }
    }
    out.into()
}

fn icon_png(app: &std::path::Path) -> Option<Vec<u8>> {
    let run = |cmd: &str, args: &[&std::ffi::OsStr]| {
        Command::new(cmd)
            .args(args)
            .output()
            .ok()
            .filter(|o| o.status.success())
    };
    let plist = app.join("Contents/Info.plist");
    let name = run(
        "/usr/bin/plutil",
        &["-extract", "CFBundleIconFile", "raw", "-o", "-"]
            .map(AsRef::as_ref)
            .into_iter()
            .chain([plist.as_os_str()])
            .collect::<Vec<_>>(),
    )?;
    let name = String::from_utf8(name.stdout).ok()?;
    let mut icns = app.join("Contents/Resources").join(name.trim());
    if icns.extension().is_none() {
        icns.set_extension("icns");
    }
    let tmp = std::env::temp_dir().join(format!("saowei-icon-{}.png", std::process::id()));
    let args = ["-s", "format", "png", "-Z", "80"].map(AsRef::as_ref);
    run(
        "/usr/bin/sips",
        &args
            .into_iter()
            .chain([icns.as_os_str(), "--out".as_ref(), tmp.as_os_str()])
            .collect::<Vec<_>>(),
    )?;
    let png = std::fs::read(&tmp).ok();
    let _ = std::fs::remove_file(&tmp);
    png
}

fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(data.len() * 4 / 3 + 4);
    for c in data.chunks(3) {
        let n = u32::from(c[0]) << 16 | u32::from(*c.get(1).unwrap_or(&0)) << 8 | u32::from(*c.get(2).unwrap_or(&0));
        for i in 0..4 {
            s.push(if i <= c.len() {
                T[(n >> (18 - 6 * i) & 63) as usize] as char
            } else {
                '='
            });
        }
    }
    s
}

/// 和界面程序放在一起的命令行程序，定时任务用它。
fn program() -> Option<PathBuf> {
    let p = std::env::current_exe().ok()?.with_file_name("saowei");
    p.is_file().then_some(p)
}

/// 把安装技能的那段话放进剪贴板。
fn copy_skill() -> Result<(), String> {
    let failed = || saowei_core::tr!("没复制成功，请再试一次", "Couldn't copy. Try again");
    let bin = program().ok_or(saowei_core::tr!(
        "找不到命令行程序，请用打包好的扫尾打开",
        "Can't find the command-line tool. Open the packaged Saowei app instead."
    ))?;
    let text = advise::install_text(&bin)?;
    let mut copy = Command::new("/usr/bin/pbcopy")
        .env("LC_CTYPE", "UTF-8")
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|_| failed())?;
    let wrote = copy
        .stdin
        .take()
        .is_some_and(|mut i| i.write_all(text.as_bytes()).is_ok());
    match copy.wait() {
        Ok(s) if wrote && s.success() => Ok(()),
        _ => Err(failed()),
    }
}

fn is_demo() -> bool {
    std::env::var_os("SAOWEI_ROOT").is_some()
}

fn stash(env: &Env, set: &RuleSet) -> Value {
    // 名称按规则编号查当前语言的；规则已经不在时，用当时记下的名称。
    let title = |rule: &str, saved: &str| set.rule(rule).map_or(saved, |r| r.title()).to_owned();
    let list: Vec<Value> = quarantine::list(env)
        .into_iter()
        .map(|e| {
            let from = e.from.first().map(|p| env.display(p));
            json!({"id": e.id, "name": title(&e.rule, &e.name), "rule": e.rule, "at": e.at, "expires": e.expires, "biggest": e.biggest, "bytes": e.bytes, "from": from})
        })
        .collect();
    let log: Vec<Value> = log::load(env)
        .into_iter()
        .take(3000)
        .map(|r| {
            let from = r.from.first().map(|p| env.display(p));
            json!({"at": r.at, "action": r.action, "label": r.action.label(), "auto": r.auto, "name": title(&r.rule, &r.name), "rule": r.rule, "from": from,
                   "bytes": r.bytes, "files": r.files, "biggest": r.biggest})
        })
        .collect();
    let on = program().is_some_and(|p| auto::enabled(env, &p));
    json!({"type": "stash", "data": list, "log": log, "now": env.now,
           "auto": {"on": on, "allowed": auto::allowed(env)}})
}

fn error(text: String) -> Value {
    json!({"type": "error", "text": text})
}

fn notice(text: String) -> Value {
    json!({"type": "notice", "text": text})
}
