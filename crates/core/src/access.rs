//! 哪些位置因为没有权限没扫到。只试着打开，不读内容。

use crate::env::Env;
use crate::rules::{Kind, RuleSet};
use crate::workspace;
use serde::Serialize;
use std::collections::BTreeSet;
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

/// 系统会单独问你要不要允许的文件夹。
const PERSONAL: [&str; 3] = ["Documents", "Desktop", "Downloads"];

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Blocked {
    pub path: PathBuf,
    pub shown: String,
    /// 能在"系统设置"的隐私里打开。不是的话，是文件夹自己的读取权限不够。
    pub privacy: bool,
}

pub fn blocked(env: &Env, set: &RuleSet) -> Vec<Blocked> {
    let mut found = BTreeSet::new();
    let mut add = |p: PathBuf| {
        let personal = PERSONAL
            .iter()
            .map(|n| env.home.join(n))
            .find(|d| p.starts_with(d) && denied(fs::read_dir(d)));
        found.insert(match personal {
            Some(d) => (d, true),
            None => (p, false),
        });
    };
    for rule in set.rules.iter().filter(|r| r.kind == Kind::Entries) {
        for pattern in &rule.paths {
            let fixed: Vec<&str> = pattern.split('/').take_while(|s| !s.contains(['*', '['])).collect();
            let at = fixed.iter().fold(env.expand(&rule.base), |p, s| p.join(s));
            if shut(&at) {
                add(at);
            }
        }
    }
    for (p, _) in workspace::recorded(env) {
        if shut(&p) {
            add(p);
        }
    }
    let mut out: Vec<Blocked> = Vec::new();
    for (path, privacy) in found {
        // 上一级已经列出来的，里面的不重复列。
        if !out.iter().any(|b| path.starts_with(&b.path)) {
            out.push(Blocked {
                shown: env.display(&path),
                path,
                privacy,
            });
        }
    }
    out
}

/// 是目录但打不开，或者连它在不在都不让看。文件和不存在的都不算。
fn shut(p: &Path) -> bool {
    match fs::metadata(p) {
        Ok(m) => m.is_dir() && denied(fs::read_dir(p)),
        Err(e) => e.kind() == ErrorKind::PermissionDenied,
    }
}

fn denied<T>(r: io::Result<T>) -> bool {
    r.is_err_and(|e| e.kind() == ErrorKind::PermissionDenied)
}
