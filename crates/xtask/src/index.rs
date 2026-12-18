//! 文件索引生成与校验：扫描 `crates/*/src` 与内置资源目录，原子更新或比对 `docs/FILE_INDEX.md`。

use std::{fs, io, path::Path};

use super::{
    Entry, collect_assets, collect_by_ext, render_index, repo_root, strip_bom, to_slash,
    usage_error,
};

const START: &str = "<!-- index:start -->";
const END: &str = "<!-- index:end -->";
/// 接近上限提醒阈值（非阻断）。
const WARN_LINES: usize = 600;
/// `AGENTS.md` 约定的单文件建议上限（非阻断）。
const MAX_RECOMMENDED_LINES: usize = 700;

pub(super) fn parse_index_args(args: &[String]) -> Option<bool> {
    match args {
        [] => Some(false),
        [flag] if flag == "--check" => Some(true),
        _ => None,
    }
}

pub(super) fn validate_doc_line(doc: &str) -> Option<&'static str> {
    if doc.is_empty() {
        return Some("首行 `//!` 后没有职责描述");
    }
    if doc.ends_with(['，', ',', '：', ':', '、', '（', '(']) {
        return Some("首行 `//!` 以未完结标点结尾，请写成完整的一句话");
    }
    None
}

/// 转义 Markdown 表格单元格内容：折叠换行、避免重复转义已有 `\|`。
pub(super) fn escape_cell(doc: &str) -> String {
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
pub(super) fn code_span(text: &str) -> String {
    let safe = text.replace(['`', '\r', '\n'], "");
    format!("`{}`", escape_cell(&safe))
}

/// 生成按 Rust 模块树排列的排序键：
/// crate 顶层 `lib.rs`/`main.rs`/`mod.rs` 置顶，子目录仅 `mod.rs` 置顶；
/// `foo.rs` 严格排在 `foo/` 子树之前，且子树紧随其后。
pub(super) fn module_sort_key(rel_src: &str) -> Vec<(u8, String)> {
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

/// 统一把换行归一化为 LF 后替换索引标记区间，避免 Windows CRLF 下误报过期或产生混合换行。
pub(super) fn splice_index(existing: &str, body: &str) -> Result<(String, String), String> {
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

pub(super) fn index_command(args: &[String]) -> i32 {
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
