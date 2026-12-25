//! 卸载应用：找出装了哪些应用、各自留下了什么，勾选的移到暂存区。
//! 只认有确切依据的位置：应用和它自带组件的编号（Bundle ID）、应用名、"厂商/应用名"，不按相似的名字猜。

use crate::clean::{Line, Outcome, Progress, Summary};
use crate::env::{self, Env};
use crate::fsx;
use crate::i18n::pick;
use crate::inuse::InUse;
use crate::quarantine::{self, Batch};
use crate::{keep, safety, scan};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

/// 记录和暂存区里用的编号。
pub const RULE: &str = "app";

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    App,
    Data,
    Cache,
    Log,
    Settings,
    /// 开机或登录时自动运行的。
    Startup,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::App => pick("应用本身", "The app"),
            Kind::Data => pick("数据", "Data"),
            Kind::Cache => pick("缓存", "Caches"),
            Kind::Log => pick("日志", "Logs"),
            Kind::Settings => pick("设置", "Settings"),
            Kind::Startup => pick("自动运行", "Startup"),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Part {
    pub id: String,
    pub kind: Kind,
    pub label: &'static str,
    pub path: PathBuf,
    pub shown: String,
    /// 删掉后真正能腾出的空间。
    pub bytes: u64,
    pub files: u64,
    /// 有的内容没有权限读，实际会更多。
    pub partial: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct App {
    pub id: String,
    pub name: String,
    pub bundle: String,
    pub path: PathBuf,
    pub parts: Vec<Part>,
    pub bytes: u64,
    /// 上次使用的时间。查不到就没有。
    pub used: Option<i64>,
    /// 不归你所有，卸载时要输入管理员密码。
    pub admin: bool,
}

/// 装着的全部应用，量好大小。只读。
pub fn list(env: &Env) -> Vec<App> {
    let mut all = find(env);
    let jobs: Vec<Mutex<&mut App>> = all.iter_mut().map(Mutex::new).collect();
    let next = AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..8 {
            s.spawn(|| {
                while let Some(job) = jobs.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let mut app = job.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                    for p in &mut app.parts {
                        let u = fsx::measure(&p.path);
                        // 应用运行时，系统会给它做一份共享的副本，这时算出来几乎腾不出空间。
                        // 卸载前一定要先退出，副本随之消失，所以应用本身按占用算。
                        let bytes = if p.kind == Kind::App { u.bytes } else { u.reclaim };
                        (p.bytes, p.files, p.partial) = (bytes, u.files, u.unreadable > 0);
                    }
                    app.bytes = app.parts.iter().map(|p| p.bytes).sum();
                }
            });
        }
    });
    drop(jobs);
    let paths: Vec<PathBuf> = all.iter().map(|a| a.path.clone()).collect();
    for (app, used) in all.iter_mut().zip(ask(&paths, "kMDItemLastUsedDate")) {
        app.used = used.and_then(|s| parse_date(&s)).or_else(|| settings_changed(app));
    }
    all
}

/// 只找，不量大小。
fn find(env: &Env) -> Vec<App> {
    let mut bundles = Vec::new();
    for dir in &env.app_dirs {
        for p in children(dir) {
            if is_app(&p) {
                bundles.push(p);
            } else if p.is_dir() && !is_link(&p) {
                // 有的应用装在自己的文件夹里，往下看一层。
                bundles.extend(children(&p).into_iter().filter(|p| is_app(p)));
            }
        }
    }
    let me = std::env::current_exe().unwrap_or_default();
    bundles.retain(|p| !me.starts_with(p));
    let lib = Library::open(env);
    // 名字用访达里显示的，比如 WeChat.app 显示成"微信"。
    let shown = ask(&bundles, "kMDItemDisplayName");
    let next = AtomicUsize::new(0);
    let found: Mutex<Vec<(usize, App)>> = Mutex::default();
    std::thread::scope(|s| {
        for _ in 0..8 {
            s.spawn(|| {
                loop {
                    let n = next.fetch_add(1, Ordering::Relaxed);
                    let Some(p) = bundles.get(n) else { break };
                    let shown = shown[n].as_deref().map(|s| s.trim_end_matches(".app"));
                    if let Some(app) = read(env, &lib, p.clone(), shown) {
                        let mut all = found.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                        all.push((n, app));
                    }
                }
            });
        }
    });
    let mut found = found.into_inner().unwrap_or_else(std::sync::PoisonError::into_inner);
    found.sort_by_key(|(n, _)| *n);
    let mut all: Vec<App> = found.into_iter().map(|(_, app)| app).collect();
    // 同一个位置有两个应用认领，就谁都不算，免得卸一个伤了另一个。
    // 一个应用的文件夹里装着另一个应用的，外面那个也不算。
    let mut claims: HashMap<PathBuf, usize> = HashMap::new();
    for part in all.iter().flat_map(|a| &a.parts) {
        for (n, p) in key(&part.path).ancestors().enumerate() {
            let c = claims.entry(p.to_owned()).or_default();
            *c += if n == 0 { 1 } else { 2 };
        }
    }
    for app in &mut all {
        app.parts.retain(|p| claims[&key(&p.path)] == 1);
    }
    all
}

fn read(env: &Env, lib: &Library, path: PathBuf, shown: Option<&str>) -> Option<App> {
    let (bundle, title) = info(&path)?;
    // 苹果自己的应用不列；扫尾不卸载自己。
    if bundle.starts_with("com.apple.") || bundle == "app.saowei.mac" {
        return None;
    }
    let name = path.file_stem()?.to_string_lossy().into_owned();
    let id = scan::id_of(&path);
    let mut found = vec![(Kind::App, path.clone())];
    let mut seen: HashSet<PathBuf> = HashSet::from([key(&path)]);
    for (kind, p) in leftovers(
        lib,
        &path,
        &bundle,
        &[name.as_str(), title.as_str(), shown.unwrap_or(&name)],
    ) {
        // 路径里有快捷链接的，或在保护名单里的，一开始就不列。
        if safety::movable(env, &p).is_ok() && seen.insert(key(&p)) {
            found.push((kind, p));
        }
    }
    // 自己的一个文件夹在另一个里面时，只留外面的，不重复算。
    let keys: Vec<PathBuf> = found.iter().map(|(_, p)| key(p)).collect();
    found.retain(|(_, p)| !keys.iter().any(|k| *k != key(p) && key(p).starts_with(k)));
    found.sort_by_key(|(kind, _)| *kind);
    let parts = found
        .into_iter()
        .map(|(kind, path)| Part {
            id: format!("{id}-{}", scan::id_of(&path)),
            kind,
            label: kind.label(),
            shown: env.display(&path),
            path,
            bytes: 0,
            files: 0,
            partial: false,
        })
        .collect();
    Some(App {
        admin: !mine(env, &path),
        id,
        name: shown.map_or(name, str::to_owned),
        bundle,
        path,
        parts,
        bytes: 0,
        used: None,
    })
}

/// 资源库里几个放应用数据的文件夹，各有哪些内容。只列一次，之后按名字查，不分大小写。
struct Library(HashMap<&'static str, HashMap<String, PathBuf>>);

const PLACES: &[(Kind, &str, &str)] = &[
    (Kind::Data, "Application Support", ""),
    (Kind::Data, "Containers", ""),
    (Kind::Data, "Application Scripts", ""),
    (Kind::Data, "WebKit", ""),
    (Kind::Data, "Saved Application State", ".savedState"),
    (Kind::Cache, "Caches", ""),
    (Kind::Cache, "Caches", ".ShipIt"),
    (Kind::Cache, "HTTPStorages", ""),
    (Kind::Cache, "HTTPStorages", ".binarycookies"),
    (Kind::Log, "Logs", ""),
    (Kind::Settings, "Preferences", ".plist"),
    (Kind::Startup, "LaunchAgents", ".plist"),
];

/// 按名字找的地方。
const NAMED: &[(Kind, &str)] = &[
    (Kind::Data, "Application Support"),
    (Kind::Cache, "Caches"),
    (Kind::Log, "Logs"),
];

/// 从编号和名字看不出来、逐个核对过的：应用编号，和它另外用的编号或文件夹。
/// `/` 是下一层，末尾的 `*` 是版本号。
const KNOWN: &[(&str, &[&str])] = &[
    (
        "5ZSL2CJU2T.com.dingtalk.mac",
        &["com.alibaba.DingTalkMac", "DingTalkMac"],
    ),
    ("com.baidu.BaiduNetdisk-mac", &["baidunetdisk"]),
    ("com.citrolabs.ego.lite", &["Citro Labs/ego lite"]),
    ("com.jetbrains.intellij", &["JetBrains/IntelliJIdea*"]),
    ("com.microsoft.VSCode", &["Code"]),
    ("com.netease.uuremote", &["com.netease.uuremote.updater"]),
    ("com.openai.codex", &["Codex"]),
    (
        "com.tencent.workbuddy.mac",
        &["com.tencent.workbuddy.mac.BundleMigration"],
    ),
];

impl Library {
    fn open(env: &Env) -> Self {
        let lib = env.home.join("Library");
        Self(PLACES.iter().map(|(_, dir, _)| (*dir, index(&lib.join(dir)))).collect())
    }

    fn get(&self, dir: &str, name: &str) -> Option<&PathBuf> {
        self.0.get(dir)?.get(&name.to_lowercase())
    }

    /// 名单里的写法：`厂商/名字`、`厂商/名字*`。
    fn known(&self, dir: &str, spec: &str) -> Vec<PathBuf> {
        let Some((folder, name)) = spec.split_once('/') else {
            return self.get(dir, spec).cloned().into_iter().collect();
        };
        let inside = self.get(dir, folder).filter(|p| !is_link(p)).map(|p| index(p));
        let name = name.to_lowercase();
        let fits = |n: &str| match name.strip_suffix('*') {
            Some(head) => n
                .strip_prefix(head)
                .is_some_and(|v| v.starts_with(|c: char| c.is_ascii_digit())),
            None => n == name,
        };
        let mut all: Vec<PathBuf> = inside
            .into_iter()
            .flatten()
            .filter(|(n, _)| fits(n))
            .map(|(_, p)| p)
            .collect();
        all.sort();
        all
    }
}

fn index(dir: &Path) -> HashMap<String, PathBuf> {
    let name = |p: &PathBuf| p.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
    children(dir).into_iter().map(|p| (name(&p), p)).collect()
}

/// 资源库里属于这个应用的位置。
fn leftovers(lib: &Library, app: &Path, bundle: &str, names: &[&str]) -> Vec<(Kind, PathBuf)> {
    let known = KNOWN
        .iter()
        .find(|(id, _)| *id == bundle)
        .map_or(&[][..], |(_, more)| *more);
    let mut ids: Vec<String> = Vec::new();
    if own_bundle(bundle) {
        ids.push(bundle.to_owned());
        ids.extend(inner_ids(app, bundle));
    }
    ids.extend(known.iter().filter(|k| own_bundle(k)).map(|k| (*k).to_owned()));
    let mut out = Vec::new();
    for id in &ids {
        for (kind, dir, tail) in PLACES {
            out.extend(lib.get(dir, &format!("{id}{tail}")).map(|p| (*kind, p.clone())));
        }
    }
    // 编号的最后一段常常就是文件夹名，但只在厂商自己的文件夹里才认。
    let mut parts = bundle.rsplit('.');
    let (last, vendor) = (parts.next().unwrap_or_default(), parts.next().unwrap_or_default());
    let vendor = Some(vendor).filter(|v| own_bundle(bundle) && bundle.split('.').count() >= 3 && v.len() >= 3);
    for (kind, dir) in NAMED {
        out.extend(known.iter().flat_map(|k| lib.known(dir, k)).map(|p| (*kind, p)));
        let sure = || names.iter().filter(|n| own_name(n));
        out.extend(sure().filter_map(|n| lib.get(dir, n)).map(|p| (*kind, p.clone())));
        // 自动更新下载的安装包。
        let updater = sure().map(|n| format!("{n}-updater"));
        out.extend(updater.flat_map(|n| {
            let deep = lib.known(dir, &format!("Caches/{n}"));
            deep.into_iter()
                .chain(lib.get(dir, &n).cloned())
                .map(|p| (Kind::Cache, p))
        }));
        let Some(folder) = vendor.and_then(|v| lib.get(dir, v)).filter(|p| !is_link(p)) else {
            continue;
        };
        let inside = index(folder);
        let same = names.iter().copied().chain([last]).filter(|n| n.chars().count() >= 3);
        out.extend(
            same.filter_map(|n| inside.get(&n.to_lowercase()))
                .map(|p| (*kind, p.clone())),
        );
    }
    out
}

/// 应用里自带的小组件（共享扩展、后台程序等）的编号。它们的数据也是这个应用的。
/// 只认和应用同一家、同一组的编号，别家的通用组件不算。
fn inner_ids(app: &Path, bundle: &str) -> Vec<String> {
    let group = bundle
        .rsplit_once('.')
        .map(|(g, _)| g)
        .filter(|g| g.split('.').count() >= 3);
    [
        "PlugIns",
        "Extensions",
        "XPCServices",
        "Library/LoginItems",
        "Frameworks",
        "MacOS",
    ]
    .iter()
    .flat_map(|d| children(&app.join("Contents").join(d)))
    .filter(|p| p.extension().is_some_and(|e| e == "app" || e == "appex" || e == "xpc") && !is_link(p))
    .filter_map(|p| info(&p))
    .map(|(id, _)| id)
    .filter(|id| {
        let under = |g: &str| id.strip_prefix(g).is_some_and(|rest| rest.starts_with('.'));
        own_bundle(id) && (under(bundle) || group.is_some_and(under))
    })
    .collect()
}

/// 编号要像 `com.example.App`，不能带会跳到别处的字符。
/// `com.github.Electron` 是没改编号的软件共用的，不能算给某一个应用。
fn own_bundle(b: &str) -> bool {
    !b.eq_ignore_ascii_case("com.github.Electron")
        && b.split('.').count() >= 2
        && b.split('.').all(|s| !s.is_empty())
        && b.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
}

/// 这些名字是好几个应用共用的文件夹，不能算给某一个应用。
fn own_name(n: &str) -> bool {
    const SHARED: &[&str] = &[
        "adobe",
        "apple",
        "cache",
        "caches",
        "code",
        "data",
        "google",
        "homebrew",
        "java",
        "jetbrains",
        "logs",
        "microsoft",
        "mozilla",
        "node",
        "python",
        "saowei",
        "tencent",
    ];
    n.chars().count() >= 2 && !n.starts_with('.') && !n.contains('/') && !SHARED.contains(&n.to_lowercase().as_str())
}

/// 请系统授权，把这些应用的所有者改成你。成功后给出最新的"谁在运行"，因为输密码可能花了很久。
pub type Grant<'a> = dyn FnMut(&[&App]) -> Result<InUse, String> + 'a;

/// 勾选的移到暂存区；`now` 是立刻删除。`ids` 是各部分的编号。
/// 有要密码的应用，全部检查过之后用 `grant` 一起问一次。
pub fn uninstall(
    env: &Env,
    apps: &[App],
    ids: &[String],
    now: bool,
    inuse: &InUse,
    grant: &mut Grant,
    watch: &mut dyn FnMut(Progress),
) -> Summary {
    let free = || env::disk_space(&env.home).map_or(0, |d| d.0);
    let mut sum = Summary {
        free_before: free(),
        ..Summary::default()
    };
    let ids: HashSet<&String> = ids.iter().collect();
    let chosen: Vec<(&App, Vec<&Part>)> = apps
        .iter()
        .map(|a| (a, a.parts.iter().filter(|p| ids.contains(&p.id)).collect::<Vec<_>>()))
        .filter(|(_, parts)| !parts.is_empty())
        .collect();
    // 重新找一遍，列表是旧的也不会动错地方。
    let fresh = find(env);
    let total: u64 = chosen.iter().flat_map(|(_, p)| p).map(|p| p.bytes).sum();
    let locked: Vec<&App> = chosen
        .iter()
        .filter(|(app, parts)| {
            parts.iter().any(|p| p.kind == Kind::App && !mine(env, &p.path))
                && ready(env, app, parts, &fresh, inuse).is_ok()
        })
        .map(|(app, _)| *app)
        .collect();
    let granted = if locked.is_empty() { None } else { Some(grant(&locked)) };
    let inuse = match &granted {
        Some(Ok(latest)) => latest,
        _ => inuse,
    };
    let mut seen = 0;
    for (n, (app, parts)) in chosen.iter().enumerate() {
        let bytes: u64 = parts.iter().map(|p| p.bytes).sum();
        watch(progress(n, chosen.len(), seen, total, &sum, &app.name));
        seen += bytes;
        // 沙盒里的数据由系统看管，可能移不动。单独处理，移不动也不耽误其他的。
        let (boxed, plain): (Vec<&Part>, Vec<&Part>) = parts.iter().partition(|p| sandboxed(env, &p.path));
        for group in [plain, boxed].into_iter().filter(|g| !g.is_empty()) {
            let bytes = group.iter().map(|p| p.bytes).sum();
            let refused = granted.as_ref().and_then(|g| g.as_ref().err());
            let refused = refused.filter(|_| locked.iter().any(|a| a.id == app.id));
            let outcome = match refused.map_or_else(|| ready(env, app, &group, &fresh, inuse), |e| Err(e.clone())) {
                Err(why) => Outcome::Skipped(why),
                Ok(()) => match take(env, app, &group, now) {
                    Ok(o) => o,
                    Err(e) => Outcome::Failed(e),
                },
            };
            let failed = matches!(outcome, Outcome::Skipped(_) | Outcome::Failed(_));
            match outcome {
                Outcome::Deleted => sum.deleted += bytes,
                Outcome::Quarantined => sum.quarantined += bytes,
                _ => {}
            }
            sum.lines.push(Line {
                id: app.id.clone(),
                shown: app.name.clone(),
                bytes,
                outcome,
            });
            // 应用本身没动成，它的数据也留着，不然应用还在，东西却没了。
            if failed {
                break;
            }
        }
    }
    watch(progress(chosen.len(), chosen.len(), seen, total, &sum, ""));
    sum.free_after = free();
    sum
}

fn progress(done: usize, total: usize, seen: u64, all: u64, sum: &Summary, shown: &str) -> Progress {
    let share = |a: f64, b: f64| if b > 0.0 { a / b } else { 1.0 };
    Progress {
        done,
        total,
        cleaned: sum.deleted + sum.quarantined,
        part: f64::midpoint(share(done as f64, total as f64), share(seen as f64, all as f64)),
        shown: shown.to_owned(),
    }
}

fn ready(env: &Env, app: &App, parts: &[&Part], fresh: &[App], inuse: &InUse) -> Result<(), String> {
    let now = fresh.iter().find(|a| a.path == app.path && a.bundle == app.bundle);
    let Some(now) = now else {
        return Err(crate::tr!("应用已经不在了，或者变了", "The app is gone or has changed"));
    };
    if inuse.is_unknown() {
        return Err(crate::tr!(
            "没查到哪些应用在运行，请再试一次",
            "Couldn't check which apps are running. Try again"
        ));
    }
    let file = app.path.file_name().unwrap_or_default().to_string_lossy();
    if inuse.app_running(&file) {
        return Err(crate::tr!("请先退出它", "Quit it first"));
    }
    let list = keep::load(env);
    if list.broken {
        return Err(keep::broken_text());
    }
    for p in parts {
        if !now.parts.iter().any(|f| f.path == p.path) {
            return Err(crate::tr!("{} 已经变了", "{} has changed", p.shown));
        }
        if list.covers(&p.path) {
            return Err(scan::Status::Kept.label());
        }
        safety::movable(env, &p.path)?;
        // 应用本身可以请系统授权，别的不归你的就不动。
        if p.kind != Kind::App && !mine(env, &p.path) {
            return Err(crate::tr!("{} 不归你所有", "{} doesn't belong to you", p.shown));
        }
    }
    Ok(())
}

/// 系统不让动别的应用时，告诉用户去哪里打开。
fn blocked(e: &str) -> String {
    crate::tr!(
        "{e}。如果是没有权限，请在“系统设置 → 隐私与安全性 → App 管理”里打开扫尾",
        "{e}. If it's a permission problem, turn on Saowei in System Settings → Privacy & Security → App Management"
    )
}

fn take(env: &Env, app: &App, parts: &[&Part], now: bool) -> Result<Outcome, String> {
    if let Some(p) = parts.iter().find(|p| !mine(env, &p.path)) {
        return Err(blocked(&crate::tr!(
            "{} 还是不能动",
            "{} still can't be changed",
            p.shown
        )));
    }
    let id = quarantine::store(
        env,
        Batch {
            id: parts[0].id.clone(),
            rule: RULE.to_owned(),
            name: app.name.clone(),
            expires: None,
            bytes: parts.iter().map(|p| p.bytes).sum(),
            files: parts.iter().map(|p| p.files).sum(),
            from: parts.iter().map(|p| p.path.clone()).collect(),
            auto: false,
        },
    )
    .map_err(|e| blocked(&e))?;
    if now {
        quarantine::purge(env, &id)?;
        return Ok(Outcome::Deleted);
    }
    Ok(Outcome::Quarantined)
}

/// 问系统的索引，一个应用一个答案。数目对不上就分不清谁是谁，全部不用。
fn ask(apps: &[PathBuf], what: &str) -> Vec<Option<String>> {
    if apps.is_empty() {
        return Vec::new();
    }
    let out = Command::new("/usr/bin/mdls")
        .args(["-raw", "-name", what])
        .args(apps)
        .output();
    let text = out.map_or_else(|_| String::new(), |o| String::from_utf8_lossy(&o.stdout).into_owned());
    let all: Vec<&str> = text.trim_end_matches('\0').split('\0').collect();
    if all.len() != apps.len() {
        return vec![None; apps.len()];
    }
    all.into_iter()
        .map(|s| Some(s.trim().to_owned()).filter(|s| !s.is_empty() && s != "(null)"))
        .collect()
}

/// 设置文件最近的改动。系统索引查不到上次使用的时间时，拿它代替。
fn settings_changed(app: &App) -> Option<i64> {
    let settings = app.parts.iter().filter(|p| p.kind == Kind::Settings);
    settings
        .filter_map(|p| fs::metadata(&p.path).ok())
        .map(|m| m.mtime())
        .max()
}

/// `2026-12-25 07:54:48 +0000` 换成 Unix 秒。
fn parse_date(s: &str) -> Option<i64> {
    let mut parts = s.split_whitespace();
    let (day, time) = (parts.next()?, parts.next()?);
    let nums = |s: &str, c| s.split(c).map(|n| n.parse().ok()).collect::<Option<Vec<i64>>>();
    let (d, t) = (nums(day, '-')?, nums(time, ':')?);
    let ([y, m, d], [h, min, sec]) = (d.as_slice(), t.as_slice()) else {
        return None;
    };
    // 从 3 月算起，闰日就落在一年的最后。
    let (y, m) = if *m <= 2 { (y - 1, m + 9) } else { (*y, m - 3) };
    let days = y * 365 + y.div_euclid(4) - y.div_euclid(100) + y.div_euclid(400) + (153 * m + 2) / 5 + d - 1 - 719_468;
    Some(days * 86400 + h * 3600 + min * 60 + sec)
}

/// 应用编号和显示的名称。
fn info(app: &Path) -> Option<(String, String)> {
    let plist = app.join("Contents/Info.plist");
    let out = Command::new("/usr/bin/plutil")
        .args(["-convert", "json", "-o", "-"])
        .arg(&plist)
        .output()
        .ok()
        .filter(|o| o.status.success());
    let get = |key: &str| {
        let one = Command::new("/usr/bin/plutil")
            .args(["-extract", key, "raw", "-o", "-"])
            .arg(&plist)
            .output()
            .ok()
            .filter(|o| o.status.success())?;
        Some(String::from_utf8_lossy(&one.stdout).trim().to_owned())
    };
    // 有的设置里带日期，整份转不了，就一项一项取。
    if let Some(v) = out.and_then(|o| serde_json::from_slice::<serde_json::Value>(&o.stdout).ok()) {
        let text = |k: &str| v[k].as_str().unwrap_or_default().to_owned();
        return Some((text("CFBundleIdentifier"), text("CFBundleName"))).filter(|(id, _)| !id.is_empty());
    }
    Some((get("CFBundleIdentifier")?, get("CFBundleName").unwrap_or_default()))
}

fn children(dir: &Path) -> Vec<PathBuf> {
    let mut all: Vec<PathBuf> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| !p.file_name().unwrap_or_default().to_string_lossy().starts_with('.'))
        .collect();
    all.sort();
    all
}

fn is_link(p: &Path) -> bool {
    fs::symlink_metadata(p).is_ok_and(|m| m.file_type().is_symlink())
}

fn is_app(p: &Path) -> bool {
    p.extension().is_some_and(|e| e == "app") && !is_link(p) && p.is_dir()
}

fn mine(env: &Env, p: &Path) -> bool {
    fs::symlink_metadata(p).is_ok_and(|m| m.uid() == env.uid)
}

fn sandboxed(env: &Env, p: &Path) -> bool {
    p.starts_with(env.home.join("Library/Containers"))
}

/// 磁盘不分大小写，比较时统一成小写。
fn key(p: &Path) -> PathBuf {
    PathBuf::from(p.to_string_lossy().to_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates() {
        assert_eq!(parse_date("1970-01-01 00:00:00 +0000"), Some(0));
        assert_eq!(parse_date("2024-02-29 12:00:00 +0000"), Some(1_709_208_000));
        assert_eq!(parse_date("2026-12-25 07:54:48 +0000"), Some(1_798_185_288));
        assert_eq!(parse_date("(null)"), None);
    }

    #[test]
    fn names_that_are_not_ours() {
        for bad in ["", "App", "com..x", "../x.y", "com.x/y", "com.x y"] {
            assert!(!own_bundle(bad), "{bad}");
        }
        assert!(own_bundle("com.example.My-App"));
        for bad in ["Google", "microsoft", ".ssh", "a/b", "X", ""] {
            assert!(!own_name(bad), "{bad}");
        }
        assert!(own_name("OBS") && own_name("微信"));
    }
}
