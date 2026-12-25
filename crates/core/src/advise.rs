//! 让 Agent 帮忙看：给它一份只读的清单，和一份说明书（技能）。清理仍由用户在扫尾里点。

use crate::i18n::pick;
use crate::rules::Level;
use crate::scan::{Item, Report};
use serde_json::{Value, json};
use std::path::Path;

/// 逐项列出的上限。只列大的，Agent 读得完，也少带出一些文件夹名称。
const TOP: usize = 80;

/// 给 Agent 看的清单：每一类的合计，加上最大的一些条目。
pub fn summary(r: &Report) -> Value {
    let groups: Vec<Value> = r
        .rules
        .iter()
        .filter_map(|rule| {
            let list: Vec<&Item> = r.items.iter().filter(|i| i.rule == rule.id).collect();
            let bytes: u64 = list.iter().map(|i| i.bytes).sum();
            (bytes > 0).then(|| {
                let good = list.iter().filter(|i| i.status.cleanable());
                json!({
                    "agent": rule.agent, "category": rule.title(), "level": rule.level,
                    "count": list.len(), "bytes": bytes, "cleanable_bytes": good.map(|i| i.reclaim).sum::<u64>(),
                    "why": rule.why_text(), "after_cleaning": rule.effect_text(),
                })
            })
        })
        .collect();
    let mut items: Vec<&Item> = r.items.iter().filter(|i| r.rule_of(i).level != Level::Keep).collect();
    items.sort_by_key(|i| std::cmp::Reverse((i.status.cleanable(), i.reclaim.max(1))));
    let more = items.len().saturating_sub(TOP);
    let items: Vec<Value> = items
        .into_iter()
        .take(TOP)
        .map(|i| {
            let rule = r.rule_of(i);
            json!({
                "path": i.path, "agent": rule.agent, "category": rule.title(), "level": rule.level,
                "bytes": i.bytes, "cleanable_bytes": if i.status.cleanable() { i.reclaim } else { 0 },
                "idle_days": (r.taken_at - i.newest).max(0) / 86400,
                "status": serde_json::to_value(&i.status).map(|v| v["kind"].clone()).unwrap_or_default(),
                "note": i.status.label(),
                "work_inside": i.outcomes.as_ref().map(|o| &o.sample),
            })
        })
        .collect();
    json!({
        "read_only": pick("这份清单只供查看和给建议。清理由用户在扫尾里点。", "For looking and suggesting only. The user cleans in Saowei."),
        "complete": !r.inuse_unknown, "not_scanned": r.blocked.iter().map(|b| &b.shown).collect::<Vec<_>>(), "disk_free": r.disk_free, "disk_total": r.disk_total,
        "groups": groups, "items": items, "items_not_listed": more,
    })
}

/// 终端里能直接用的写法，路径里有空格和引号也不会断开。
fn quoted(p: &Path) -> String {
    format!("'{}'", p.to_string_lossy().replace('\'', r"'\''"))
}

/// 从安装包或系统的临时位置打开时，路径过一会儿就失效，不能写进技能。
fn settled(bin: &Path) -> Result<(), String> {
    let shown = bin.to_string_lossy();
    if shown.starts_with("/Volumes/") || shown.contains("/AppTranslocation/") {
        return Err(crate::tr!(
            "先把扫尾拖进“应用程序”文件夹，从那里打开，再来一次",
            "Move Saowei to the Applications folder, open it from there, and try again"
        ));
    }
    Ok(())
}

/// 把技能存到 `dir` 下的 saowei 文件夹，返回存好的文件。不覆盖别的技能。
pub fn export(bin: &Path, dir: &Path) -> Result<std::path::PathBuf, String> {
    settled(bin)?;
    let folder = dir.join("saowei");
    let to = folder.join("SKILL.md");
    if std::fs::read_to_string(&to).is_ok_and(|old| !old.starts_with("---\nname: saowei\n"))
        || std::fs::symlink_metadata(&to).is_ok_and(|m| !m.is_file())
    {
        return Err(crate::tr!(
            "那里已经有一个同名的技能，没有覆盖",
            "Another skill with this name is already there. It was not replaced"
        ));
    }
    std::fs::create_dir_all(&folder)
        .and_then(|()| std::fs::write(&to, skill(bin)))
        .map_err(|e| crate::tr!("没导出成功：{e}", "Couldn't export: {e}"))?;
    Ok(to)
}

/// 技能的全文，里面写着命令行程序现在的位置。
pub fn skill(bin: &Path) -> String {
    pick(include_str!("../skill/zh.md"), include_str!("../skill/en.md")).replace("{bin}", &quoted(bin))
}

/// 复制给 Agent 的一段话。它照着做，就把技能装好了。
pub fn install_text(bin: &Path) -> Result<String, String> {
    settled(bin)?;
    let bin = quoted(bin);
    Ok(crate::tr!(
        "请帮我安装“扫尾”技能，以后用它帮我看 Mac 上有什么能清理的。\n\n\
         1. 运行 {bin} skill，它会输出技能的全文。\n\
         2. 把全文原样存成 SKILL.md，放进你的个人技能文件夹下的 saowei 文件夹。Claude Code 是 ~/.claude/skills/saowei/SKILL.md，Codex 是 ~/.codex/skills/saowei/SKILL.md。你不支持技能的话，跳过这一步。\n\
         3. 照技能里写的看一遍，告诉我建议清什么、留什么。只给建议，不要清理。",
        "Please install the “Saowei” skill, so you can tell me what can be cleaned on my Mac.\n\n\
         1. Run {bin} skill. It prints the full text of the skill.\n\
         2. Save that text unchanged as SKILL.md in a folder named saowei inside your personal skills folder. For Claude Code that is ~/.claude/skills/saowei/SKILL.md, and for Codex ~/.codex/skills/saowei/SKILL.md. Skip this step if you don't support skills.\n\
         3. Follow the skill and tell me what you suggest cleaning and keeping. Suggest only. Don't clean anything."
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skill_names_the_command() {
        let text = skill(Path::new("/Applications/扫尾.app/Contents/MacOS/saowei"));
        assert!(text.starts_with("---\nname: saowei\n"));
        assert!(text.contains("'/Applications/扫尾.app/Contents/MacOS/saowei' advise"));
        assert!(!text.contains("{bin}"));
    }

    #[test]
    fn quotes_in_the_path_stay_inside() {
        assert_eq!(quoted(Path::new("/a b/it's")), r"'/a b/it'\''s'");
    }

    #[test]
    fn export_never_replaces_another_skill() {
        let dir = tempfile::tempdir().unwrap();
        let bin = Path::new("/Applications/扫尾.app/Contents/MacOS/saowei");
        let to = export(bin, dir.path()).unwrap();
        assert!(to.ends_with("saowei/SKILL.md"));
        export(bin, dir.path()).unwrap();
        std::fs::write(&to, "别的技能").unwrap();
        assert!(export(bin, dir.path()).is_err());
        assert_eq!(std::fs::read_to_string(&to).unwrap(), "别的技能");
    }

    #[test]
    fn a_temporary_place_is_refused() {
        assert!(install_text(Path::new("/Volumes/扫尾/扫尾.app/Contents/MacOS/saowei")).is_err());
        assert!(install_text(Path::new("/private/var/folders/x/AppTranslocation/y/saowei")).is_err());
        assert!(install_text(Path::new("/Applications/扫尾.app/Contents/MacOS/saowei")).is_ok());
    }
}
