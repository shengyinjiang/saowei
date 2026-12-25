//! "以后别清"的名单。名单里的东西，手动和自动清理都不动。

use crate::env::Env;
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Default)]
pub struct KeepList {
    pub paths: Vec<PathBuf>,
    /// 名单文件在，但读不出来。这时当作全部都要留，不能当作没有名单。
    pub broken: bool,
}

fn file(env: &Env) -> PathBuf {
    env.data_dir.join("别清.json")
}

pub fn load(env: &Env) -> KeepList {
    let broken = KeepList {
        paths: Vec::new(),
        broken: true,
    };
    let text = match fs::read_to_string(file(env)) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return KeepList::default(),
        Err(_) => return broken,
    };
    let list = serde_json::from_str::<Value>(&text).ok().and_then(|v| {
        v["paths"]
            .as_array()?
            .iter()
            .map(|p| p.as_str().map(PathBuf::from))
            .collect::<Option<Vec<_>>>()
    });
    list.map_or(broken, |paths| KeepList { paths, broken: false })
}

impl KeepList {
    /// 自己在名单里、在名单里的目录下面，或者包着名单里的东西，都不能清。
    pub fn covers(&self, path: &Path) -> bool {
        self.broken || self.paths.iter().any(|k| path.starts_with(k) || k.starts_with(path))
    }
}

pub fn set(env: &Env, path: &Path, on: bool) -> Result<(), String> {
    let mut list = load(env);
    if list.broken {
        return Err(broken_text());
    }
    list.paths.retain(|p| p != path);
    if on {
        list.paths.push(path.to_path_buf());
    }
    let to = file(env);
    let tmp = to.with_extension("tmp");
    // 先写好再换上，写到一半断电也不会弄坏名单。
    fs::create_dir_all(&env.data_dir)
        .and_then(|()| fs::write(&tmp, json!({ "paths": list.paths }).to_string()))
        .and_then(|()| fs::rename(&tmp, &to))
        .map_err(|e| crate::tr!("名单没存成：{e}", "Couldn't save the list: {e}"))
}

pub fn broken_text() -> String {
    crate::tr!(
        "“以后别清”的名单读不出来，先都不清",
        "The “never clean” list can't be read, so nothing is cleaned"
    )
}
