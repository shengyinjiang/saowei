//! 扫尾桌面应用：系统自带的网页视图显示界面，内核负责全部文件操作。
//! 界面只能传条目编号，不能传路径；路径只从最近一次扫描结果里取。

mod design;

use muda::{AboutMetadata, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use saowei_core::clean::{self, Options, Outcome};
use saowei_core::i18n::pick;
use saowei_core::inuse::InUse;
use saowei_core::rules::RuleSet;
use saowei_core::scan::{self, Report};
use saowei_core::{Env, admin, advise, apps, auto, history, keep, log, quarantine, update, usage};
use serde::Deserialize;
use serde_json::{Value, json};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError, mpsc};
use std::time::{Duration, Instant};
use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::platform::macos::WindowBuilderExtMacOS;
use tao::window::{Theme, WindowBuilder};
use wry::WebViewBuilder;

#[derive(Debug, Deserialize)]
#[serde(tag = "cmd", rename_all = "lowercase")]
enum Request {
    Scan,
    Clean {
        ids: Vec<String>,
        rescue: bool,
        now: bool,
    },
    Stash,
    Restore {
        ids: Vec<String>,
    },
    Purge {
        ids: Vec<String>,
    },
    Reveal {
        id: String,
    },
    Auto {
        on: bool,
    },
    Lang {
        value: String,
    },
    /// 以后别清。`id` 是条目编号，或者工作目录的路径，都只认最近一次扫描里有的。
    Keep {
        id: String,
        on: bool,
    },
    /// 原来的位置被占了，选个文件夹另存。
    SaveAs {
        ids: Vec<String>,
    },
    /// 选好文件夹之后由界面线程发出，网页里发不了。
    #[serde(skip)]
    RestoreTo {
        ids: Vec<String>,
        dir: PathBuf,
    },
    /// 打开系统设置里的文件夹权限。
    Privacy {
        /// 要“完全磁盘访问权限”，不只是几个文件夹。
        #[serde(default)]
        all: bool,
    },
    /// 每个 Agent 一共占多少。
    Usage,
    /// 去 GitHub 看有没有新版。只有用户点了才会联网。
    Update,
    /// 下载新版，换好后重新打开。
    Install,
    /// 开关自动更新。
    AutoUpdate {
        on: bool,
    },
    /// 打开下载页。自动更新不成时用。
    Download,
    /// 外观：跟随系统、浅色、深色。
    Look {
        value: String,
    },
    /// 装了哪些应用。
    Apps,
    /// 卸载。`ids` 是应用各部分的编号，只认最近一次列出来的。
    Uninstall {
        ids: Vec<String>,
        now: bool,
    },
    Drag,
}

fn page() -> String {
    include_str!("../ui/index.html")
        .replace("/*STYLE*/", &(design::css() + include_str!("../ui/style.css")))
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
    let work = tx.clone();

    // 清理的事排队在一个线程里做，界面不会卡，也不会同时清理两次。
    // 应用页另用一个线程，不用等扫描；两边要动文件时，靠 auto::lock 错开。
    let (apps_tx, apps_rx) = mpsc::channel::<Request>();
    // 设置也另用一个线程，点了马上变，不排在扫描后面。
    let (set_tx, set_rx) = mpsc::channel::<Request>();
    for rx in [rx, apps_rx, set_rx] {
        let proxy = proxy.clone();
        std::thread::spawn(move || {
            let mut worker = Worker::new();
            for req in rx {
                let now = proxy.clone();
                for reply in worker.handle(req, &mut |v| drop(now.send_event(v))) {
                    if proxy.send_event(reply).is_err() {
                        return;
                    }
                }
            }
        });
    }

    // 自动更新打开时，每天最多看一次有没有新版。一直开着不关也会看。
    let news = events.create_proxy();
    std::thread::spawn(move || {
        loop {
            if update::auto()
                && Env::detect().is_ok_and(|e| update::due(&e.data_dir))
                && let Some(v) = fetch_update()
            {
                let _ = news.send_event(v);
            }
            std::thread::sleep(Duration::from_secs(3600));
        }
    });

    let mut menu = build_menu();
    menu.init_for_nsapp();
    let picked = events.create_proxy();
    let done = events.create_proxy();
    MenuEvent::set_event_handler(Some(Arc::new(move |e: MenuEvent| {
        let _ = picked.send_event(json!({"type": "menu", "id": e.id.0}));
    })));

    let window = WindowBuilder::new()
        .with_title(pick("扫尾", "Saowei"))
        .with_title_hidden(true)
        .with_titlebar_transparent(true)
        .with_fullsize_content_view(true)
        .with_inner_size(LogicalSize::new(900.0, 640.0))
        .with_min_inner_size(LogicalSize::new(720.0, 520.0))
        .with_theme(theme(&saowei_core::i18n::look()))
        .build(&events)
        .expect("窗口打不开");

    let webview = WebViewBuilder::new()
        .with_html(page())
        .with_initialization_script(format!(
            "window.LANG = '{}'; window.LANG_CHOICE = '{}'; window.LOOK = '{}'; window.VERSION = '{}'; window.UPDATED = {}; window.AUTO_UPDATE = {};",
            pick("zh", "en"),
            saowei_core::i18n::choice(),
            saowei_core::i18n::look(),
            env!("CARGO_PKG_VERSION"),
            just_updated(),
            update::auto(),
        ))
        .with_ipc_handler(move |msg| {
            match serde_json::from_str::<Request>(msg.body()) {
                // 拖动窗口要马上响应，不排队。
                Ok(Request::Drag) => drop(drag.send_event(json!({"type": "drag"}))),
                Ok(Request::SaveAs { ids }) => drop(drag.send_event(json!({"type": "saveas", "ids": ids}))),
                // 网络可能很慢，不占着干活的线程。
                Ok(Request::Update) => {
                    let net = drag.clone();
                    std::thread::spawn(move || net.send_event(check_update()));
                }
                Ok(Request::AutoUpdate { on }) => {
                    let net = drag.clone();
                    std::thread::spawn(move || {
                        let can = std::env::current_exe().map_err(|e| e.to_string()).and_then(|e| update::bundle(&e));
                        let done = if on { can.map(drop) } else { Ok(()) }.and_then(|()| update::set_auto(on));
                        if let Err(e) = done {
                            let _ = net.send_event(toast(Err(e)));
                        } else if net.send_event(json!({"type": "autoupdate", "on": on})).is_ok()
                            && on
                            && let Some(v) = fetch_update()
                        {
                            let _ = net.send_event(v);
                        }
                    });
                }
                Ok(Request::Install) => {
                    let net = drag.clone();
                    std::thread::spawn(move || {
                        let done = install_update(&mut |v| drop(net.send_event(v)))
                            .unwrap_or_else(|e| json!({"type": "updatefailed", "text": e}));
                        let _ = net.send_event(done);
                    });
                }
                Ok(req @ (Request::Apps | Request::Uninstall { .. })) => drop(apps_tx.send(req)),
                Ok(
                    req @ (Request::Lang { .. }
                    | Request::Look { .. }
                    | Request::Auto { .. }
                    | Request::Privacy { .. }
                    | Request::Download),
                ) => drop(set_tx.send(req)),
                Ok(req) => {
                    // 编号可能是哪一边的，两边都找一下。
                    if let Request::Reveal { id } = &req {
                        let _ = apps_tx.send(Request::Reveal { id: id.clone() });
                    }
                    let _ = tx.send(req);
                }
                Err(_) => {}
            }
        })
        // 界面全在程序里，不打开任何外部网页。
        .with_navigation_handler(|url| url.starts_with("about:") || url.starts_with("data:"))
        .build(&window)
        .expect("界面打不开");

    events.run(move |event, _, flow| {
        *flow = ControlFlow::Wait;
        match event {
            Event::UserEvent(reply) if reply["type"] == "drag" => {
                let _ = window.drag_window();
            }
            Event::UserEvent(e) if e["type"] == "menu" && e["id"] == EXPORT => {
                let choose = rfd::AsyncFileDialog::new()
                    .set_parent(&window)
                    .set_title(pick("导出到哪个文件夹", "Export to"))
                    .pick_folder();
                let done = done.clone();
                // 等你选文件夹的时候，界面照常能用。
                std::thread::spawn(move || {
                    if let Some(dir) = pollster::block_on(choose) {
                        let _ = done.send_event(export_skill(dir.path()));
                    }
                });
            }
            Event::UserEvent(e) if e["type"] == "restart" => {
                let app = PathBuf::from(e["app"].as_str().unwrap_or_default());
                // 演示时把演示用的设置带过去，不碰真实文件。
                let keep: Vec<(String, String)> = std::env::vars()
                    .filter(|(k, _)| is_demo() && k.starts_with("SAOWEI_"))
                    .collect();
                let _ = update::reopen(&app, &keep);
                *flow = ControlFlow::Exit;
            }
            Event::UserEvent(e) if e["type"] == "saveas" => {
                let mut choose = rfd::AsyncFileDialog::new()
                    .set_parent(&window)
                    .set_title(pick("另存到哪个文件夹", "Save to"));
                // 演示时从演示文件夹选起，不碰真实文件。
                if let Some(root) = std::env::var_os("SAOWEI_ROOT") {
                    choose = choose.set_directory(PathBuf::from(root).join("home"));
                }
                let choose = choose.pick_folder();
                let work = work.clone();
                let ids: Vec<String> = serde_json::from_value(e["ids"].clone()).unwrap_or_default();
                std::thread::spawn(move || {
                    if let Some(dir) = pollster::block_on(choose) {
                        let dir = dir.path().to_path_buf();
                        let _ = work.send(Request::RestoreTo { ids, dir });
                    }
                });
            }
            Event::UserEvent(e) if e["type"] == "menu" && e["id"] == UPDATE => {
                let done = done.clone();
                std::thread::spawn(move || done.send_event(check_update()));
            }
            Event::UserEvent(e) if e["type"] == "menu" && e["id"] == LICENSE => {
                if let Err(e) = open_license() {
                    let _ = done.send_event(toast(Err(e)));
                }
            }
            Event::UserEvent(e) if e["type"] == "menu" && e["id"] == RULES => {
                let _ = done.send_event(json!({"type": "goto", "view": "rules"}));
            }
            Event::UserEvent(e) if e["type"] == "menu" && e["id"] == COPY => {
                let _ = done.send_event(copy_skill());
            }
            Event::UserEvent(reply) => {
                if reply["type"] == "look" {
                    window.set_theme(theme(reply["value"].as_str().unwrap_or_default()));
                }
                if reply["type"] == "lang" {
                    // 屏幕顶上的菜单也换成新选的语言。
                    let new = build_menu();
                    new.init_for_nsapp();
                    drop(std::mem::replace(&mut menu, new));
                }
                let _ = webview.evaluate_script(&format!("saowei.receive({reply})"));
            }
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => *flow = ControlFlow::Exit,
            Event::LoopDestroyed => swap_on_exit(),
            _ => {}
        }
    });
}

/// 测试用，只在演示数据下可用：从标准输入逐行读请求，逐行输出回应，不开窗口。
fn stdio() {
    let mut worker = Worker::new();
    for line in std::io::stdin().lines().map_while(Result::ok) {
        let replies = match serde_json::from_str::<Request>(&line) {
            Ok(req) => worker.handle(req, &mut |_| {}),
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

const EXPORT: &str = "export-skill";
const COPY: &str = "copy-skill";
const UPDATE: &str = "update";
const LICENSE: &str = "license";
const RULES: &str = "rules";

fn build_menu() -> Menu {
    let menu = Menu::new();
    let app = Submenu::new(pick("扫尾", "Saowei"), true);
    let _ = app.append_items(&[
        &PredefinedMenuItem::about(Some(pick("关于扫尾", "About Saowei")), Some(about())),
        &MenuItem::with_id(UPDATE, pick("检查更新…", "Check for Updates…"), true, None),
        &MenuItem::with_id(LICENSE, pick("查看许可协议", "View License"), true, None),
        &MenuItem::with_id(RULES, pick("清理清单", "What Gets Cleaned"), true, None),
        &PredefinedMenuItem::separator(),
        &MenuItem::with_id(EXPORT, pick("导出 Skill…", "Export Skill…"), true, None),
        &MenuItem::with_id(
            COPY,
            pick("复制 Skill 安装提示词", "Copy Skill Install Prompt"),
            true,
            None,
        ),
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
    apps: Vec<apps::App>,
}

impl Worker {
    fn new() -> Self {
        Self {
            set: RuleSet::builtin(),
            report: None,
            archive: None,
            apps: Vec::new(),
        }
    }

    /// `emit` 用来在做完之前先报进度。
    fn handle(&mut self, req: Request, emit: &mut dyn FnMut(Value)) -> Vec<Value> {
        // 每次都重新取时间，窗口开很久也不会用旧时间判断。
        let env = match Env::detect() {
            Ok(e) => e,
            Err(e) => return vec![error(e)],
        };
        match req {
            Request::Scan => {
                // 先给上次的结果，不用干等。
                if self.report.is_none() {
                    ["report", "usage"]
                        .iter()
                        .filter_map(|n| recall(&env, n))
                        .for_each(&mut *emit);
                    emit(stash(&env, &self.set));
                }
                if let Ok(_lock) = auto::lock(&env) {
                    quarantine::purge_expired(&env);
                }
                let report = scan::run(&env, &self.set);
                let now = history::snapshot(&report);
                let growth = history::growth(&history::load(&env), &now, &report);
                let _ = history::append(&env, &now);
                let msg = json!({"type": "report", "data": report, "growth": growth, "icons": icons(&self.set), "demo": is_demo()});
                remember(&env, "report", &msg);
                let out = vec![msg, stash(&env, &self.set)];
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
                let mut last: Option<Instant> = None;
                let sum = clean::run_watched(
                    &env,
                    report,
                    &ids,
                    &Options {
                        rescue,
                        now,
                        auto: false,
                    },
                    // 小文件一秒能清几百个，隔一会儿报一次就够了；最后一次一定报。
                    &mut |p| {
                        if p.done == p.total || last.is_none_or(|t| t.elapsed() >= Duration::from_millis(60)) {
                            last = Some(Instant::now());
                            emit(json!({"type": "progress", "data": p}));
                        }
                    },
                );
                let gone = |id: &str| {
                    sum.lines.iter().any(|l| {
                        l.id == id && matches!(l.outcome, Outcome::Deleted | Outcome::Stashed | Outcome::Quarantined)
                    })
                };
                // 项目的大小跟着减掉，不用重新扫描。
                for w in &mut report.workspaces {
                    let inside = |i: &&saowei_core::scan::Item| i.workspace.as_ref() == Some(&w.path) && gone(&i.id);
                    let freed: u64 = report.items.iter().filter(inside).map(|i| i.bytes).sum();
                    w.bytes = w.bytes.saturating_sub(freed);
                }
                report.items.retain(|i| !gone(&i.id));
                report.disk_free = sum.free_after;
                self.archive.clone_from(&sum.archive);
                // 下次打开时，清掉的不能又冒出来。
                if let Some(mut old) = recall(&env, "report") {
                    old["data"] = json!(report);
                    remember(&env, "report", &old);
                }
                vec![
                    json!({"type": "report", "data": report, "demo": is_demo()}),
                    stash(&env, &self.set),
                    json!({"type": "cleaned", "data": sum}),
                ]
            }
            Request::Stash => vec![stash(&env, &self.set)],
            Request::Update => vec![check_update()],
            // 要重新打开窗口，只在有窗口时做。
            Request::Install | Request::AutoUpdate { .. } => vec![],
            Request::Download => {
                let _ = Command::new("/usr/bin/open")
                    .arg(format!("{}/latest", update::RELEASES))
                    .status();
                vec![]
            }
            Request::Look { value } => match saowei_core::i18n::set_look(&value) {
                Ok(()) => vec![json!({"type": "look", "value": value})],
                Err(e) => vec![error(e)],
            },
            Request::Lang { value } => match saowei_core::i18n::set_choice(&value) {
                // 暂存和记录里的名称跟着换。
                Ok(()) => vec![
                    json!({"type": "lang", "lang": pick("zh", "en"), "choice": value}),
                    stash(&env, &self.set),
                ],
                Err(e) => vec![error(e)],
            },
            Request::Drag => vec![],
            Request::Privacy { all } => {
                let pane = if all {
                    "Privacy_AllFiles"
                } else {
                    "Privacy_FilesAndFolders"
                };
                let _ = Command::new("/usr/bin/open")
                    .arg(format!(
                        "x-apple.systempreferences:com.apple.preference.security?{pane}"
                    ))
                    .status();
                vec![]
            }
            Request::Usage => match &self.report {
                Some(r) => {
                    let msg = json!({"type": "usage", "data": usage::measure(&env, &self.set, r)});
                    remember(&env, "usage", &msg);
                    vec![msg]
                }
                None => vec![],
            },
            Request::Apps => {
                if self.apps.is_empty() {
                    ["appicons", "apps"]
                        .iter()
                        .filter_map(|n| recall(&env, n))
                        .for_each(&mut *emit);
                }
                self.apps = apps::list(&env);
                // 先把列表显示出来，图标随后补上。
                let list = json!({"type": "apps", "data": self.apps});
                remember(&env, "apps", &list);
                emit(list);
                let icons = json!({"type": "appicons", "data": app_icons(&self.apps)});
                remember(&env, "appicons", &icons);
                vec![icons]
            }
            Request::Uninstall { ids, now } => {
                let _lock = match auto::lock(&env) {
                    Ok(l) => l,
                    Err(e) => return vec![error(e)],
                };
                let inuse = InUse::snapshot();
                let mut grant = |list: &[&apps::App]| {
                    let names: Vec<&str> = list.iter().map(|a| a.name.as_str()).collect();
                    let names = names.join(pick("、", ", "));
                    let paths: Vec<_> = list.iter().map(|a| a.path.as_path()).collect();
                    let prompt = saowei_core::tr!("扫尾要卸载 {names}", "Saowei wants to uninstall {names}");
                    admin::own(env.uid, &paths, &prompt).map(|()| InUse::snapshot())
                };
                let sum = apps::uninstall(&env, &self.apps, &ids, now, &inuse, &mut grant, &mut |p| {
                    emit(json!({"type": "progress", "data": p}));
                });
                self.apps = apps::list(&env);
                let list = json!({"type": "apps", "data": self.apps});
                remember(&env, "apps", &list);
                vec![
                    list,
                    stash(&env, &self.set),
                    json!({"type": "disk", "free": sum.free_after}),
                    json!({"type": "cleaned", "data": sum}),
                ]
            }
            Request::Keep { id, on } => {
                let Some(report) = &mut self.report else {
                    return vec![error(saowei_core::tr!("请先扫描", "Scan first"))];
                };
                let items = report.items.iter().filter(|i| i.id == id).map(|i| &i.path);
                let spaces = report.workspaces.iter().map(|w| &w.path);
                let Some(path) = items
                    .chain(spaces.filter(|p| p.as_path() == Path::new(&id)))
                    .next()
                    .cloned()
                else {
                    return vec![error(saowei_core::tr!(
                        "没找到这一项，请重新扫描",
                        "Not found. Scan again"
                    ))];
                };
                if let Err(e) = keep::set(&env, &path, on) {
                    return vec![error(e)];
                }
                report.apply_keep(&keep::load(&env));
                let last = if on {
                    notice(saowei_core::tr!("以后不会清它", "Saowei won't clean it"))
                } else {
                    notice(saowei_core::tr!(
                        "已取消，又可以清了",
                        "Undone. It can be cleaned again"
                    ))
                };
                vec![json!({"type": "report", "data": report, "demo": is_demo()}), last]
            }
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
                let (taken, ids): (Vec<String>, Vec<String>) =
                    ids.into_iter().partition(|id| quarantine::occupied(&env, id));
                let errors: Vec<String> = ids
                    .iter()
                    .filter_map(|id| quarantine::restore(&env, id).err())
                    .collect();
                // 原来的位置有新内容的，问要不要另存。
                let left: Vec<Value> = quarantine::list(&env)
                    .iter()
                    .filter(|e| taken.contains(&e.id))
                    .map(|e| json!({"id": e.id, "from": e.from.first().map(|p| env.display(p))}))
                    .collect();
                let mut out = vec![stash(&env, &self.set)];
                if let Some(e) = errors.last() {
                    out.push(error(saowei_core::tr!(
                        "{} 项没放回：{e}",
                        "{} items not put back: {e}",
                        errors.len()
                    )));
                } else if !ids.is_empty() {
                    out.push(notice(saowei_core::tr!("已放回 {} 项", "Put back {} items", ids.len())));
                }
                if !left.is_empty() {
                    out.push(json!({"type": "occupied", "data": left}));
                }
                out
            }
            // 选文件夹要在界面线程里弹窗，不会走到这里。
            Request::SaveAs { .. } => vec![],
            Request::RestoreTo { ids, dir } => {
                let _lock = match auto::lock(&env) {
                    Ok(l) => l,
                    Err(e) => return vec![error(e)],
                };
                let mut saved = Vec::new();
                let mut errors = Vec::new();
                for id in &ids {
                    match quarantine::restore_to(&env, id, &dir) {
                        Ok(to) => saved.extend(to),
                        Err(e) => errors.push(e),
                    }
                }
                if let Some(p) = saved.first().filter(|_| !is_demo()) {
                    let _ = Command::new("/usr/bin/open").arg("-R").arg(p).status();
                }
                let last = match errors.last() {
                    Some(e) => error(saowei_core::tr!(
                        "{} 项没另存：{e}",
                        "{} items not saved: {e}",
                        errors.len()
                    )),
                    None => notice(saowei_core::tr!("已另存到 {}", "Saved to {}", env.display(&dir))),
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
                        .or_else(|| {
                            let mut parts = self.apps.iter().flat_map(|a| &a.parts);
                            parts.find(|p| p.id == id).map(|p| p.path.clone())
                        })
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

/// 应用列表的图标，几个线程一起读。
fn app_icons(list: &[apps::App]) -> Value {
    let next = AtomicUsize::new(0);
    let found: Vec<(String, Value)> = std::thread::scope(|s| {
        let work = || {
            let mut out = Vec::new();
            while let Some(a) = list.get(next.fetch_add(1, Ordering::Relaxed)) {
                if let Some(png) = icon_png(&a.path) {
                    out.push((a.id.clone(), format!("data:image/png;base64,{}", base64(&png)).into()));
                }
            }
            out
        };
        let jobs: Vec<_> = (0..6).map(|_| s.spawn(work)).collect();
        jobs.into_iter().filter_map(|j| j.join().ok()).flatten().collect()
    });
    found.into_iter().collect::<serde_json::Map<_, _>>().into()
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
    static COUNT: AtomicUsize = AtomicUsize::new(0);
    let n = COUNT.fetch_add(1, Ordering::Relaxed);
    let tmp = std::env::temp_dir().join(format!("saowei-icon-{}-{n}.png", std::process::id()));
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

/// 只弹一句提示，不影响正在进行的扫描。
fn toast(result: Result<String, String>) -> Value {
    json!({"type": "toast", "text": result.unwrap_or_else(|e| e)})
}

fn tool() -> Result<PathBuf, String> {
    program().ok_or(saowei_core::tr!(
        "找不到命令行程序，请用打包好的扫尾打开",
        "Can't find the command-line tool. Open the packaged Saowei app instead."
    ))
}

/// 打包时放进应用里的许可协议。
fn open_license() -> Result<(), String> {
    let file = std::env::current_exe()
        .ok()
        .and_then(|p| Some(p.parent()?.parent()?.join("Resources/LICENSE.txt")))
        .filter(|p| p.is_file())
        .ok_or(saowei_core::tr!(
            "没找到许可协议，请用打包好的扫尾打开",
            "License not found. Open the packaged Saowei app instead."
        ))?;
    let _ = Command::new("/usr/bin/open").arg("-t").arg(file).spawn();
    Ok(())
}

fn export_skill(dir: &Path) -> Value {
    toast(tool().and_then(|bin| advise::export(&bin, dir)).map(|to| {
        let _ = Command::new("/usr/bin/open").arg("-R").arg(to).status();
        saowei_core::tr!(
            "已导出。把 saowei 文件夹放进 Agent 的技能文件夹就能用",
            "Exported. Put the saowei folder in your agent's skills folder"
        )
    }))
}

/// 把安装技能的那段话放进剪贴板。
fn copy_skill() -> Value {
    let copy = |text: String| {
        let mut p = Command::new("/usr/bin/pbcopy")
            .env("LC_CTYPE", "UTF-8")
            .stdin(Stdio::piped())
            .spawn()
            .ok()?;
        p.stdin.take()?.write_all(text.as_bytes()).ok()?;
        p.wait().ok()?.success().then_some(())
    };
    toast(tool().and_then(|bin| advise::install_text(&bin)).and_then(|text| {
        copy(text).ok_or(saowei_core::tr!("没复制成功，请再试一次", "Couldn't copy. Try again"))?;
        Ok(saowei_core::tr!(
            "已复制，粘贴给 Claude Code 或 Codex 就能安装",
            "Copied. Paste it to Claude Code or Codex to install"
        ))
    }))
}

fn is_demo() -> bool {
    std::env::var_os("SAOWEI_ROOT").is_some()
}

/// 问 GitHub 最新发布的是哪一版。只取版本号，不发送任何数据。
fn check_update() -> Value {
    let now = env!("CARGO_PKG_VERSION");
    match update::latest() {
        Some(r) => {
            let newer = update::numbers(&r.version) > update::numbers(now);
            json!({"type": "update", "now": now, "latest": r.version, "newer": newer})
        }
        None => json!({"type": "update", "now": now}),
    }
}

/// 自动下好的新版，等退出时换上。更新的整个过程都占着它，不会同时下载两份。
static READY: Mutex<Option<update::Ready>> = Mutex::new(None);

/// 下载新版换上去，成了就通知窗口重新打开。
fn install_update(emit: &mut dyn FnMut(Value)) -> Result<Value, String> {
    let env = Env::detect()?;
    let app = update::bundle(&std::env::current_exe().map_err(|e| e.to_string())?)?;
    let mut ready = READY.lock().unwrap_or_else(PoisonError::into_inner);
    // 正在清理时不能换。锁一直占着，直到退出。
    let lock = auto::lock(&env)?;
    let new = update::latest()
        .ok_or_else(|| saowei_core::tr!("没连上 GitHub，过一会儿再试", "Couldn't reach GitHub. Try again later"))?;
    if update::numbers(&new.version) <= update::numbers(env!("CARGO_PKG_VERSION")) {
        return Err(saowei_core::tr!("已经是最新版", "This is the latest version"));
    }
    // 自动下好的就是这一版，直接用；是更早的就先删掉。
    let next = match ready.take().filter(|r| r.version == new.version) {
        Some(r) => r,
        None => update::prepare(&app, &new, &mut |step| {
            emit(match step {
                update::Step::Download(part) => json!({"type": "updating", "part": part}),
                update::Step::Install => json!({"type": "updating"}),
            });
        })?,
    };
    next.swap(env!("CARGO_PKG_VERSION"))?;
    std::mem::forget(lock);
    Ok(json!({"type": "restart", "app": app}))
}

/// 自动更新：有新版就在后台下好。不成就算了，下次再试，不打扰人。
fn fetch_update() -> Option<Value> {
    let env = Env::detect().ok()?;
    let app = update::bundle(&std::env::current_exe().ok()?).ok()?;
    let mut ready = READY.lock().unwrap_or_else(PoisonError::into_inner);
    let new = update::latest()?;
    let have = ready.as_ref().map_or(env!("CARGO_PKG_VERSION"), |r| &r.version);
    if update::numbers(&new.version) > update::numbers(have) {
        *ready = None;
        *ready = Some(update::prepare(&app, &new, &mut |_| {}).ok()?);
    }
    update::checked(&env.data_dir);
    ready
        .as_ref()
        .map(|r| json!({"type": "updateready", "latest": r.version}))
}

/// 退出时换上自动下好的新版。正在清理、正在下载，或者开关已经关掉，就不换。
fn swap_on_exit() {
    let Some(next) = READY.try_lock().ok().and_then(|mut r| r.take()) else {
        return;
    };
    let Ok(env) = Env::detect() else { return };
    if update::auto()
        && let Ok(_lock) = auto::lock(&env)
        && next.swap(env!("CARGO_PKG_VERSION")).is_ok()
    {
        let _ = std::fs::write(env.data_dir.join(SWAPPED), "");
    }
}

/// 有这个空文件，说明上次退出时换了新版，这次打开要说一声。
const SWAPPED: &str = "刚换新版";

fn just_updated() -> bool {
    std::env::args().any(|a| a == "--updated")
        || Env::detect().is_ok_and(|e| std::fs::remove_file(e.data_dir.join(SWAPPED)).is_ok())
}

/// 记住发给界面的结果，下次打开先显示它。只是为了快，记不成也没关系。
fn remember(env: &Env, name: &str, msg: &Value) {
    let dir = env.data_dir.join("上次结果");
    let saved = json!({"version": env!("CARGO_PKG_VERSION"), "msg": msg});
    let tmp = dir.join(format!("{name}.tmp"));
    let _ = std::fs::create_dir_all(&dir)
        .and_then(|()| std::fs::write(&tmp, saved.to_string()))
        .and_then(|()| std::fs::rename(&tmp, dir.join(format!("{name}.json"))));
}

/// 上次的结果，标上 `old`。换了版本的不用。
fn recall(env: &Env, name: &str) -> Option<Value> {
    let bytes = std::fs::read(env.data_dir.join("上次结果").join(format!("{name}.json"))).ok()?;
    let mut saved: Value = serde_json::from_slice(&bytes).ok()?;
    if saved["version"] != env!("CARGO_PKG_VERSION") {
        return None;
    }
    let mut msg = saved["msg"].take();
    msg.as_object_mut()?.insert("old".to_owned(), true.into());
    Some(msg)
}

fn theme(look: &str) -> Option<Theme> {
    match look {
        "light" => Some(Theme::Light),
        "dark" => Some(Theme::Dark),
        _ => None,
    }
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
