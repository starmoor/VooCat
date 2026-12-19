//! 文件索引参数解析、首行文档校验、表格转义与模块树排序键辅助。

pub(crate) fn parse_index_args(args: &[String]) -> Option<bool> {
    match args {
        [] => Some(false),
        [flag] if flag == "--check" => Some(true),
        _ => None,
    }
}

pub(crate) fn validate_doc_line(doc: &str) -> Option<&'static str> {
    if doc.is_empty() {
        return Some("首行 `//!` 后没有职责描述");
    }
    if doc.ends_with(['，', ',', '：', ':', '、', '（', '(']) {
        return Some("首行 `//!` 以未完结标点结尾，请写成完整的一句话");
    }
    None
}

/// 转义 Markdown 表格单元格内容：折叠换行、避免重复转义已有 `\|`。
pub(crate) fn escape_cell(doc: &str) -> String {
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
pub(crate) fn code_span(text: &str) -> String {
    let safe = text.replace(['`', '\r', '\n'], "");
    format!("`{}`", escape_cell(&safe))
}

/// 生成按 Rust 模块树排列的排序键：
/// crate 顶层 `lib.rs`/`main.rs`/`mod.rs` 置顶，子目录仅 `mod.rs` 置顶；
/// `foo.rs` 严格排在 `foo/` 子树之前，且子树紧随其后。
pub(crate) fn module_sort_key(rel_src: &str) -> Vec<(u8, String)> {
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
