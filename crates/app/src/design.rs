//! 从仓库根目录的 DESIGN.md 读颜色、字号、圆角和阴影，变成界面用的 CSS 变量。
//! 改样子只改 DESIGN.md 里的表格，不用动代码。

const DESIGN: &str = include_str!("../../../DESIGN.md");

/// 表格里 `| `--名字` | `值` | …` 的每一行。第二个值是深色模式用的，没有就深浅一样。
fn tokens(md: &str) -> Vec<(&str, String)> {
    let code = |cell: &str| {
        let c = cell.trim();
        c.strip_prefix('`')?.strip_suffix('`').map(str::to_owned)
    };
    md.lines()
        .filter_map(|line| {
            let cells: Vec<&str> = line.trim().strip_prefix('|')?.split('|').collect();
            let name = cells.first()?.trim().strip_prefix('`')?.strip_suffix('`')?;
            let light = code(cells.get(1)?)?;
            name.starts_with("--")
                .then(|| match cells.get(2).and_then(|c| code(c)) {
                    Some(dark) => (name, format!("light-dark({light}, {dark})")),
                    None => (name, light),
                })
        })
        .collect()
}

pub fn css() -> String {
    let body: String = tokens(DESIGN)
        .iter()
        .map(|(name, value)| format!("  {name}: {value};\n"))
        .collect();
    format!(":root {{\n{body}}}\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    const STYLE: &str = include_str!("../ui/style.css");

    #[test]
    fn reads_tables() {
        let md = "| 名字 | 浅色 |\n|---|---|\n| `--a` | `#fff` | `#000` | 底色 |\n| `--b` | `12px` | 小字 |\n| `别的` | `x` |";
        assert_eq!(
            tokens(md),
            [("--a", "light-dark(#fff, #000)".into()), ("--b", "12px".into())]
        );
    }

    /// 样式里用到的都要在 DESIGN.md 里有，DESIGN.md 里写的也都要真的用上。
    #[test]
    fn style_and_design_agree() {
        let all = tokens(DESIGN);
        let names: HashSet<&str> = all.iter().map(|(name, _)| *name).collect();
        assert_eq!(names.len(), all.len(), "DESIGN.md 里有重名");
        for (name, value) in &all {
            assert!(
                !value.contains([';', '{', '}', '<']),
                "DESIGN.md 里 {name} 的值写错了：{value}"
            );
            assert!(
                STYLE.contains(&format!("var({name})")),
                "DESIGN.md 里的 {name} 没有用到，删掉它"
            );
        }
        for part in STYLE.split("var(").skip(1) {
            let name = part.split([')', ',']).next().unwrap();
            let local = STYLE.contains(&format!("{name}: "));
            assert!(local || names.contains(name), "{name} 没有写进 DESIGN.md");
        }
    }

    /// 颜色和字号只能写在 DESIGN.md 里。
    #[test]
    fn style_has_no_raw_values() {
        for (n, line) in STYLE.lines().enumerate() {
            // 渐隐用的遮罩只看透明度，颜色没有意义
            if line.contains("mask-image") {
                continue;
            }
            let hex = line.split('#').skip(1).any(|s| {
                let word: String = s.chars().take_while(char::is_ascii_alphanumeric).collect();
                matches!(word.len(), 3 | 4 | 6 | 8) && word.chars().all(|c| c.is_ascii_hexdigit())
            });
            let size = line.split("font-size: ").skip(1).any(|s| !s.starts_with("var("));
            assert!(
                !hex && !size && !line.contains("rgb(") && !line.contains("light-dark("),
                "style.css 第 {} 行直接写了颜色或字号，请写进 DESIGN.md：{line}",
                n + 1
            );
        }
    }
}
