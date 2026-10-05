//! 仓库工具：生成并校验 `docs/FILE_INDEX.md` 的模块树索引与内置资源清单，检查首行职责完整性与超长文件提醒。
//! 每个源文件首行必须是完整的一句话 `//! 职责描述`，索引从首行汇总生成，避免与代码漂移。用法：`cargo run -p xtask -- index [--check]`。

use std::{
    env, fs, io,
    path::{Path, PathBuf},
};

const START: &str = "<!-- index:start -->";
const END: &str = "<!-- index:end -->";
/// 接近上限提醒阈值（非阻断）。
const WARN_LINES: usize = 600;
/// `AGENTS.md` 约定的单文件建议上限（非阻断）。
const MAX_RECOMMENDED_LINES: usize = 700;
/// 额外纳入索引的内置资源与样例目录：`(相对路径, 是否必选)`。
const EXTRA_DIRS: &[(&str, bool)] = &[("crates/voocat/builtin", true), ("examples", false)];

#[derive(Debug, PartialEq, Eq)]
struct Entry {
    krate: String,
    /// 相对 `crates/<crate>/src/` 的路径，使用 `/`。
    rel_src: String,
    /// 相对仓库根的路径，用于告警输出。
    full_path: String,
    doc: String,
    lines: usize,
}

#[derive(Debug, PartialEq, Eq)]
struct AssetEntry {
    path: String,
    doc: String,
    lines: usize,
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let code = match args.first().map(String::as_str) {
        Some("index") => index_command(&args[1..]),
        _ => usage_error(),
    };
    std::process::exit(code);
}

fn usage_error() -> i32 {
    eprintln!("usage: cargo run -p xtask -- index [--check]");
    2
}

fn parse_index_args(args: &[String]) -> Option<bool> {
    match args {
        [] => Some(false),
        [flag] if flag == "--check" => Some(true),
        _ => None,
    }
}

fn repo_root() -> PathBuf {
    let manifest = env::var("CARGO_MANIFEST_DIR").expect("run through cargo");
    PathBuf::from(manifest)
        .parent()
        .and_then(Path::parent)
        .map(Path::to_path_buf)
        .expect("xtask lives at crates/xtask")
}

fn validate_doc_line(doc: &str) -> Option<&'static str> {
    if doc.is_empty() {
        return Some("首行 `//!` 后没有职责描述");
    }
    if doc.ends_with(['，', ',', '：', ':', '、', '（', '(']) {
        return Some("首行 `//!` 以未完结标点结尾，请写成完整的一句话");
    }
    None
}

/// 转义 Markdown 表格单元格内容：折叠换行、避免重复转义已有 `\|`。
fn escape_cell(doc: &str) -> String {
    let mut out = String::with_capacity(doc.len());
    let mut backslashes = 0usize;
    for ch in doc.chars() {
        match ch {
            '\r' | '\n' => {
                backslashes = 0;
                out.push(' ');
            }
            '\\' => {
                backslashes += 1;
                out.push('\\');
            }
            '|' => {
                if backslashes.is_multiple_of(2) {
                    out.push('\\');
                }
                backslashes = 0;
                out.push('|');
            }
            _ => {
                backslashes = 0;
                out.push(ch);
            }
        }
    }
    out
}

/// 安全包裹 Markdown 行内代码片段（避免值中含反引号或 `|` 破坏表格）。
fn code_span(text: &str) -> String {
    let safe = text.replace(['`', '\r', '\n'], "");
    format!("`{}`", escape_cell(&safe))
}

/// 生成按 Rust 模块树排列的排序键：
/// crate 顶层 `lib.rs`/`main.rs`/`mod.rs` 置顶，子目录仅 `mod.rs` 置顶；
/// `foo.rs` 严格排在 `foo/` 子树之前，且子树紧随其后。
fn module_sort_key(rel_src: &str) -> Vec<(u8, String)> {
    let parts: Vec<&str> = rel_src.split(['/', '\\']).collect();
    let last = parts.len().saturating_sub(1);
    parts
        .into_iter()
        .enumerate()
        .map(|(i, part)| {
            if i == last {
                let stem = part.strip_suffix(".rs").unwrap_or(part);
                let rank = if stem == "mod" || (i == 0 && matches!(stem, "lib" | "main")) {
                    0
                } else {
                    1
                };
                (rank, stem.to_string())
            } else {
                (1, part.to_string())
            }
        })
        .collect()
}

fn print_size_group(entries: &[Entry], label: &str, pred: impl Fn(usize) -> bool) {
    let mut list: Vec<&Entry> = entries.iter().filter(|e| pred(e.lines)).collect();
    if list.is_empty() {
        return;
    }
    list.sort_by(|a, b| {
        b.lines
            .cmp(&a.lines)
            .then_with(|| a.full_path.cmp(&b.full_path))
    });
    eprintln!("index: 提示——有 {} 个文件{label}：", list.len());
    for e in list {
        eprintln!("  - {} ({} 行)", e.full_path, e.lines);
    }
}

fn warn_oversized(entries: &[Entry]) {
    print_size_group(
        entries,
        &format!("超过 {MAX_RECOMMENDED_LINES} 行建议上限（不阻断校验，新增逻辑请优先拆分）"),
        |n| n > MAX_RECOMMENDED_LINES,
    );
    print_size_group(
        entries,
        &format!(
            "介于 {}–{MAX_RECOMMENDED_LINES} 行（接近上限，后续改动注意拆分）",
            WARN_LINES + 1
        ),
        |n| n > WARN_LINES && n <= MAX_RECOMMENDED_LINES,
    );
}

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

fn summarize_asset(path: &Path, text: &str) -> String {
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

fn collect_assets(root: &Path, problems: &mut Vec<String>) -> Vec<AssetEntry> {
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

fn render_index(entries: &[Entry], assets: &[AssetEntry]) -> String {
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

/// 统一把换行归一化为 LF 后替换索引标记区间，避免 Windows CRLF 下误报过期或产生混合换行。
fn splice_index(existing: &str, body: &str) -> Result<(String, String), String> {
    let normalized = existing.replace("\r\n", "\n");
    let (before, rest) = normalized
        .find(START)
        .map(|i| (&normalized[..i], &normalized[i..]))
        .ok_or_else(|| format!("docs/FILE_INDEX.md 缺少 {START}"))?;
    let after = rest
        .find(END)
        .map(|i| &rest[i + END.len()..])
        .ok_or_else(|| format!("docs/FILE_INDEX.md 缺少 {END}"))?;
    let rendered = format!("{before}{START}\n{body}{END}{after}");
    Ok((normalized, rendered))
}

fn write_atomic(path: &Path, content: &str) -> io::Result<()> {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("FILE_INDEX.md");
    let tmp = path.with_file_name(format!(".{name}.tmp.{}", std::process::id()));
    fs::write(&tmp, content)?;
    #[cfg(windows)]
    if path.exists() {
        let _ = fs::remove_file(path);
    }
    if let Err(e) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    Ok(())
}

fn index_command(args: &[String]) -> i32 {
    let Some(check) = parse_index_args(args) else {
        return usage_error();
    };
    let root = repo_root();
    let mut entries = Vec::new();
    let mut problems = Vec::new();

    let mut crates = Vec::new();
    match fs::read_dir(root.join("crates")) {
        Ok(read) => {
            for item in read {
                match item {
                    Ok(e) => match e.file_type() {
                        Ok(ft) if ft.is_dir() && !ft.is_symlink() => crates.push(e.path()),
                        Ok(_) => {}
                        Err(err) => problems.push(format!(
                            "{}: 读取类型失败：{err}",
                            to_slash(e.path().strip_prefix(&root).unwrap_or(&e.path()))
                        )),
                    },
                    Err(err) => problems.push(format!("crates: 读取目录项失败：{err}")),
                }
            }
        }
        Err(err) => {
            eprintln!("index: 读取 crates/ 失败：{err}");
            return 1;
        }
    }
    crates.sort();

    for krate_dir in crates {
        let krate = krate_dir
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_string();
        let src_dir = krate_dir.join("src");
        let mut files = Vec::new();
        collect_by_ext(&src_dir, &root, &["rs"], true, &mut files, &mut problems);
        let mut crate_entries = Vec::with_capacity(files.len());
        for file in files {
            let rel_src = to_slash(file.strip_prefix(&src_dir).unwrap_or(&file));
            let full_path = to_slash(file.strip_prefix(&root).unwrap_or(&file));
            let text = match fs::read_to_string(&file) {
                Ok(text) => text,
                // 读不了或不是 UTF-8 时别伪装成“首行不对”，把真正的原因报出来。
                Err(e) => {
                    problems.push(format!("{full_path}: 读不了：{e}"));
                    continue;
                }
            };
            let lines = text.lines().count();
            let first = strip_bom(text.lines().next().unwrap_or(""), 0);
            if let Some(doc) = first.strip_prefix("//! ") {
                let doc = doc.trim();
                if let Some(reason) = validate_doc_line(doc) {
                    problems.push(format!("{full_path}: {reason}"));
                }
                crate_entries.push(Entry {
                    krate: krate.clone(),
                    rel_src,
                    full_path,
                    doc: escape_cell(doc),
                    lines,
                });
            } else {
                problems.push(format!("{full_path}: 首行不是 `//! 职责描述`"));
            }
        }
        crate_entries.sort_by(|a, b| {
            module_sort_key(&a.rel_src)
                .cmp(&module_sort_key(&b.rel_src))
                .then_with(|| a.rel_src.cmp(&b.rel_src))
        });
        entries.extend(crate_entries);
    }

    let assets = collect_assets(&root, &mut problems);
    for p in &problems {
        eprintln!("index: {p}");
    }
    if !problems.is_empty() {
        return 1;
    }

    let body = render_index(&entries, &assets);
    let index_path = root.join("docs/FILE_INDEX.md");
    let existing = match fs::read_to_string(&index_path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("index: 读取 docs/FILE_INDEX.md 失败：{e}");
            return 1;
        }
    };
    let (normalized, rendered) = match splice_index(&existing, &body) {
        Ok(pair) => pair,
        Err(msg) => {
            eprintln!("index: {msg}");
            return 1;
        }
    };
    if rendered == normalized {
        println!(
            "index: docs/FILE_INDEX.md 已是最新，{} 个源码文件，{} 个资源/样例",
            entries.len(),
            assets.len()
        );
        warn_oversized(&entries);
        return 0;
    }
    if check {
        eprintln!(
            "index: docs/FILE_INDEX.md 的文件索引过期，跑 `cargo run -p xtask -- index` 更新"
        );
        warn_oversized(&entries);
        return 1;
    }
    if let Err(e) = write_atomic(&index_path, &rendered) {
        eprintln!("index: 写入 docs/FILE_INDEX.md 失败：{e}");
        return 1;
    }
    println!(
        "index: 已更新，{} 个源码文件，{} 个资源/样例",
        entries.len(),
        assets.len()
    );
    warn_oversized(&entries);
    0
}

fn strip_bom(line: &str, line_idx: usize) -> &str {
    if line_idx == 0 {
        line.trim_start_matches('\u{feff}')
    } else {
        line
    }
}

fn to_slash(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// 递归收集指定扩展名的普通文件；不跟随符号链接（防循环与越界读），非预期的 I/O 错误记入 `problems`。
fn collect_by_ext(
    dir: &Path,
    root: &Path,
    exts: &[&str],
    required: bool,
    out: &mut Vec<PathBuf>,
    problems: &mut Vec<String>,
) {
    let rel_dir = to_slash(dir.strip_prefix(root).unwrap_or(dir));
    let read = match fs::read_dir(dir) {
        Ok(r) => r,
        Err(e) if !required && e.kind() == io::ErrorKind::NotFound => return,
        Err(e) => {
            problems.push(format!("{rel_dir}: 读取目录失败：{e}"));
            return;
        }
    };
    for item in read {
        let e = match item {
            Ok(e) => e,
            Err(err) => {
                problems.push(format!("{rel_dir}: 读取目录项失败：{err}"));
                continue;
            }
        };
        let p = e.path();
        if e.file_name().to_str().is_some_and(|n| n.starts_with('.')) {
            continue;
        }
        let ft = match e.file_type() {
            Ok(ft) => ft,
            Err(err) => {
                let rel = to_slash(p.strip_prefix(root).unwrap_or(&p));
                problems.push(format!("{rel}: 读取文件类型失败：{err}"));
                continue;
            }
        };
        if ft.is_symlink() {
            continue;
        }
        if ft.is_dir() {
            collect_by_ext(&p, root, exts, true, out, problems);
        } else if ft.is_file()
            && p.extension()
                .and_then(|x| x.to_str())
                .is_some_and(|x| exts.contains(&x))
        {
            out.push(p);
        }
    }
}

#[cfg(test)]
mod tests;
