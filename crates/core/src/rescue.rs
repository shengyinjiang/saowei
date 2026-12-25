//! 找成果：清理前，看看目录里有没有报告、视频、文档这类值得留的东西。

use crate::fsx;
use serde::Serialize;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

const ALWAYS: &[&str] = &[
    "mp4", "mov", "webm", "wav", "mp3", "m4a", "docx", "pptx", "xlsx", "key", "pages", "numbers", "pdf", "psd", "ai",
    "sketch", "fig", "blend", "glb", "md", "csv", "tsv", "zip", "rar", "7z",
];
const IF_NAMED: &[&str] = &["html", "txt", "json"];
/// 图片大多是自动截图。名字里有中文，或有下面这些词，才像是给人看的。
const IMAGES: &[&str] = &["png", "jpg", "jpeg", "webp", "gif", "heic", "svg"];
const IMAGE_NAMES: &[&str] = &["design", "cover", "poster", "logo", "mockup"];
const NAMES: &[&str] = &[
    "报告", "结果", "结论", "总结", "成片", "成品", "终稿", "定稿", "final", "report", "summary",
];
/// 几乎每个项目都有的说明文件，不算成果。
const BOILERPLATE: &[&str] = &["readme", "changelog", "license", "contributing", "todo"];
/// 这些目录里的东西是装出来或生成出来的，不算成果。
const SKIP: &[&str] = &[
    "node_modules",
    ".git",
    "site-packages",
    ".venv",
    "venv",
    "Extensions",
    "dist-info",
    "__pycache__",
    "component_crx_cache",
];

#[derive(Debug, Clone, Default, Serialize)]
pub struct Outcomes {
    pub count: usize,
    pub bytes: u64,
    /// 前几个文件名，给界面显示。
    pub sample: Vec<String>,
    #[serde(skip)]
    pub files: Vec<PathBuf>,
}

pub fn is_outcome(rel: &Path) -> bool {
    if rel.parent().is_some_and(|p| {
        p.components()
            .any(|c| SKIP.contains(&c.as_os_str().to_string_lossy().as_ref()))
    }) {
        return false;
    }
    let ext = rel
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let stem = rel
        .file_stem()
        .map(|s| s.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if ALWAYS.contains(&ext.as_str()) {
        return !BOILERPLATE.contains(&stem.as_str());
    }
    let named = NAMES.iter().any(|n| stem.contains(n));
    if IMAGES.contains(&ext.as_str()) {
        let chinese = stem.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c));
        return named || chinese || IMAGE_NAMES.iter().any(|n| stem.contains(n));
    }
    IF_NAMED.contains(&ext.as_str()) && named
}

pub fn find(root: &Path) -> Outcomes {
    let mut o = Outcomes::default();
    let base = if root.is_file() {
        root.parent().unwrap_or(root)
    } else {
        root
    };
    fsx::walk(root, &mut |path, m| {
        if !m.is_file() || m.len() == 0 {
            return;
        }
        let rel = path.strip_prefix(base).unwrap_or(path);
        if is_outcome(rel) {
            o.count += 1;
            o.bytes += m.len();
            o.files.push(path.to_path_buf());
        }
    });
    o.files.sort();
    o.sample = o
        .files
        .iter()
        .take(6)
        .map(|p| p.strip_prefix(base).unwrap_or(p).display().to_string())
        .collect();
    o
}

/// 把成果复制到 `dest`，逐字节核对。任何一个没存成都算失败，调用方就不会去清理。
pub fn save(root: &Path, files: &[PathBuf], dest: &Path) -> Result<usize, String> {
    let base = if root.is_file() {
        root.parent().unwrap_or(root)
    } else {
        root
    };
    for src in files {
        let rel = src
            .strip_prefix(base)
            .map_err(|_| crate::tr!("成果不在目录里", "The file isn't inside the folder"))?;
        let to = dest.join(rel);
        let step = || -> std::io::Result<bool> {
            fs::create_dir_all(to.parent().unwrap_or(dest))?;
            if fs::symlink_metadata(&to).is_ok() {
                return Err(std::io::Error::other(crate::tr!(
                    "存档里已有同名文件",
                    "The archive already has a file with this name"
                )));
            }
            fs::copy(src, &to)?;
            same(src, &to)
        };
        match step() {
            Ok(true) => {}
            Ok(false) => {
                return Err(crate::tr!(
                    "{} 复制后内容不一致",
                    "{} doesn't match after copying",
                    rel.display()
                ));
            }
            Err(e) => return Err(crate::tr!("{} 没存成：{e}", "Couldn't save {}: {e}", rel.display())),
        }
    }
    Ok(files.len())
}

fn same(a: &Path, b: &Path) -> std::io::Result<bool> {
    let (mut fa, mut fb) = (fs::File::open(a)?, fs::File::open(b)?);
    if fa.metadata()?.len() != fb.metadata()?.len() {
        return Ok(false);
    }
    let (mut ba, mut bb) = (vec![0u8; 1 << 16], vec![0u8; 1 << 16]);
    loop {
        let n = fa.read(&mut ba)?;
        if n == 0 {
            return Ok(true);
        }
        fb.read_exact(&mut bb[..n])?;
        if ba[..n] != bb[..n] {
            return Ok(false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognises_outcomes() {
        assert!(is_outcome(Path::new("out/成片.mp4")));
        assert!(is_outcome(Path::new("qa-a/复核/报告.md")));
        assert!(is_outcome(Path::new("qa-a/复核/结果-1.tsv")));
        assert!(is_outcome(Path::new("qa-a/notes.md")));
        assert!(is_outcome(Path::new("registry/录像.webm")));
        assert!(!is_outcome(Path::new("pkg/README.md")));
        assert!(!is_outcome(Path::new("qa-a/shot.png")));
        assert!(!is_outcome(Path::new("node_modules/x/report.json")));
        assert!(!is_outcome(Path::new("a.js")));
        assert!(is_outcome(Path::new("out/设计稿.png")));
        assert!(is_outcome(Path::new("out/logo-v2.svg")));
        assert!(is_outcome(Path::new("out/方案.pages")));
        assert!(is_outcome(Path::new("out/交付.zip")));
        assert!(!is_outcome(Path::new("shots/step-2.jpeg")));
    }
}
