//! 内置资源摘要提取与 `docs/FILE_INDEX.md` Markdown 索引渲染。

use super::*;

/// 解析双引号/单引号字符串字面量，忽略闭合后的 `#` 行尾注释；不支持三引号多行串。
fn parse_quoted_value(raw: &str) -> Option<String> {
    let val = raw.trim_start();
    if val.starts_with("\"\"\"") || val.starts_with("'''") {
        return None;
    }
    let mut chars = val.chars();
    let quote = chars.next()?;
    if quote != '"' && quote != '\'' {
        return None;
    }
    let mut out = String::new();
    let mut escaped = false;
    for ch in chars {
        if quote == '"' && escaped {
            match ch {
                'n' | 'r' | 't' => out.push(' '),
                other => out.push(other),
            }
            escaped = false;
            continue;
        }
        if quote == '"' && ch == '\\' {
            escaped = true;
            continue;
        }
        if ch == quote {
            let trimmed = out.trim();
            return (!trimmed.is_empty()).then(|| trimmed.to_string());
        }
        out.push(ch);
    }
    None
}

/// 仅扫描 TOML 顶层（首个 `[table]` 分节头之前）的指定字符串字段。
fn parse_toml_top_string(text: &str, key: &str) -> Option<String> {
    for (idx, line) in text.lines().enumerate() {
        let trimmed = strip_bom(line, idx).trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if trimmed.starts_with('[') {
            break;
        }
        let Some(rest) = trimmed.strip_prefix(key) else {
            continue;
        };
        let Some(rest) = rest.trim_start().strip_prefix('=') else {
            continue;
        };
        if let Some(v) = parse_quoted_value(rest) {
            return Some(v);
        }
    }
    None
}

fn summarize_lua(text: &str) -> String {
    let mut in_block = false;
    for (idx, line) in text.lines().enumerate() {
        let trimmed = strip_bom(line, idx).trim();
        if in_block {
            if let Some((_, after)) = trimmed.split_once("]]") {
                in_block = false;
                let rest = after.trim();
                if !rest.is_empty() && !rest.starts_with("--") {
                    break;
                }
            }
            continue;
        }
        if trimmed.is_empty() {
            continue;
        }
        if let Some(after_open) = trimmed.strip_prefix("--[[") {
            if !after_open.contains("]]") {
                in_block = true;
            }
            continue;
        }
        let Some(comment) = trimmed.strip_prefix("--") else {
            break;
        };
        let cleaned = comment.trim_start_matches('-').trim();
        if !cleaned.is_empty() {
            return cleaned.to_string();
        }
    }
    "Lua 脚本".to_string()
}

fn summarize_json(text: &str) -> String {
    let mut depth = 0i32;
    for (idx, line) in text.lines().enumerate() {
        let trimmed = strip_bom(line, idx).trim();
        if depth == 1
            && let Some(rest) = trimmed.strip_prefix("\"description\"")
            && let Some(rest) = rest.trim_start().strip_prefix(':')
            && let Some(desc) = parse_quoted_value(rest)
        {
            return desc;
        }
        let mut in_str = false;
        let mut esc = false;
        for ch in trimmed.chars() {
            if esc {
                esc = false;
                continue;
            }
            match ch {
                '\\' if in_str => esc = true,
                '"' => in_str = !in_str,
                '{' if !in_str => depth += 1,
                '}' if !in_str => depth -= 1,
                _ => {}
            }
        }
    }
    "JSON 配置".to_string()
}

pub(super) fn summarize_asset(path: &Path, text: &str) -> String {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    let raw = match ext {
        "lua" => summarize_lua(text),
        "toml" => {
            if let Some(desc) = parse_toml_top_string(text, "description") {
                desc
            } else {
                match (
                    parse_toml_top_string(text, "name"),
                    parse_toml_top_string(text, "id"),
                ) {
                    (Some(n), Some(i)) => {
                        return format!("mod 清单：{}（{}）", escape_cell(&n), code_span(&i));
                    }
                    (Some(n), None) => format!("TOML 配置：{n}"),
                    (None, Some(i)) => return format!("mod 清单：{}", code_span(&i)),
                    (None, None) => "TOML 配置".to_string(),
                }
            }
        }
        "json" => summarize_json(text),
        _ => "资源文件".to_string(),
    };
    escape_cell(&raw)
}

pub(super) fn collect_assets(root: &Path, problems: &mut Vec<String>) -> Vec<AssetEntry> {
    let mut files = Vec::new();
    for &(dir, required) in EXTRA_DIRS {
        collect_by_ext(
            &root.join(dir),
            root,
            &["lua", "toml", "json"],
            required,
            &mut files,
            problems,
        );
    }
    let mut out = Vec::with_capacity(files.len());
    for file in files {
        let rel = to_slash(file.strip_prefix(root).unwrap_or(&file));
        let text = match fs::read_to_string(&file) {
            Ok(t) => t,
            Err(e) => {
                problems.push(format!("{rel}: 读不了：{e}"));
                continue;
            }
        };
        let lines = text.lines().count();
        let doc = summarize_asset(&file, &text);
        out.push(AssetEntry {
            path: rel,
            doc,
            lines,
        });
    }
    out.sort_by(|a, b| a.path.cmp(&b.path));
    out
}

fn format_crate_entries(list: &[&Entry]) -> String {
    let mut roots: Vec<&str> = list
        .iter()
        .filter(|e| matches!(e.rel_src.as_str(), "lib.rs" | "main.rs"))
        .map(|e| e.rel_src.as_str())
        .collect();
    roots.sort_unstable();
    roots.dedup();
    if roots.is_empty() {
        "-".to_string()
    } else {
        roots
            .into_iter()
            .map(code_span)
            .collect::<Vec<_>>()
            .join(" / ")
    }
}

pub(super) fn render_index(entries: &[Entry], assets: &[AssetEntry]) -> String {
    let mut out = String::new();
    let mut groups: Vec<(&str, Vec<&Entry>, usize)> = Vec::new();
    for e in entries {
        if let Some(group) = groups.iter_mut().find(|(k, _, _)| *k == e.krate) {
            group.1.push(e);
            group.2 += e.lines;
        } else {
            groups.push((e.krate.as_str(), vec![e], e.lines));
        }
    }

    let mut sum_files = 0usize;
    let mut sum_lines = 0usize;
    out.push_str("## Crate 总览\n\n");
    out.push_str("| Crate | 源码目录 | 文件数 | 总行数 | 入口 |\n");
    out.push_str("|---|---|---:|---:|---|\n");
    for (krate, list, total_lines) in &groups {
        sum_files += list.len();
        sum_lines += *total_lines;
        out.push_str(&format!(
            "| {} | {} | {} | {} | {} |\n",
            code_span(krate),
            code_span(&format!("crates/{krate}/src/")),
            list.len(),
            total_lines,
            format_crate_entries(list)
        ));
    }
    out.push_str(&format!(
        "| **合计** | - | **{sum_files}** | **{sum_lines}** | - |\n"
    ));

    out.push_str("\n## 源码索引\n");
    for (krate, list, total_lines) in &groups {
        out.push_str(&format!(
            "\n### {krate}（{} 个文件，{} 行）\n\n",
            list.len(),
            total_lines
        ));
        out.push_str(&format!("> 路径前缀：`crates/{krate}/src/`\n\n"));
        out.push_str("| 文件 | 职责 | 行数 |\n|---|---|---:|\n");
        for e in list {
            out.push_str(&format!(
                "| {} | {} | {} |\n",
                code_span(&e.rel_src),
                e.doc,
                e.lines
            ));
        }
    }

    if !assets.is_empty() {
        let asset_lines: usize = assets.iter().map(|a| a.lines).sum();
        out.push_str(&format!(
            "\n## 内置资源与样例（{} 个文件，{} 行）\n\n",
            assets.len(),
            asset_lines
        ));
        out.push_str("| 文件 | 说明 | 行数 |\n|---|---|---:|\n");
        for a in assets {
            out.push_str(&format!(
                "| {} | {} | {} |\n",
                code_span(&a.path),
                a.doc,
                a.lines
            ));
        }
    }
    out
}
