//! 从非测试 Rust 代码行中提取 `crate::` 顶层模块引用的辅助解析器。

use super::is_ident_byte;

/// 从非测试代码行提取全部 `crate::` 顶层模块引用：`(行号, 顶层模块, 完整片段)`。
pub(in super::super) fn extract_crate_refs(
    lines: &[(usize, String)],
) -> Vec<(usize, String, String)> {
    let mut joined = String::new();
    let mut line_starts = Vec::new();
    for (line_no, text) in lines {
        line_starts.push((joined.len(), *line_no));
        joined.push_str(text);
        joined.push('\n');
    }
    let line_of = |offset: usize| -> usize {
        match line_starts.binary_search_by_key(&offset, |&(o, _)| o) {
            Ok(i) => line_starts[i].1,
            Err(i) => line_starts[i.saturating_sub(1)].1,
        }
    };

    let bytes = joined.as_bytes();
    let mut out = Vec::new();
    let mut pos = 0;
    while let Some(rel) = joined[pos..].find("crate::") {
        let abs = pos + rel;
        let left_ok = abs == 0 || !is_ident_byte(bytes[abs - 1]);
        let after = abs + "crate::".len();
        pos = after;
        if !left_ok || after >= bytes.len() {
            continue;
        }
        if bytes[after] == b'{' {
            if let Some(close) = find_matching_brace(bytes, after) {
                for (item_off, item) in split_top_level_commas(&joined, after + 1, close) {
                    let trimmed = item.trim();
                    if let Some(seg) = leading_ident(trimmed) {
                        out.push((line_of(item_off), seg.to_string(), trimmed.to_string()));
                    }
                }
            }
        } else if let Some(seg) = leading_ident(&joined[after..]) {
            let tail_end = joined[after..]
                .find([';', ',', ')', ']', '}', '\n'])
                .map_or(joined.len(), |d| after + d);
            out.push((
                line_of(abs),
                seg.to_string(),
                joined[after..tail_end].trim().to_string(),
            ));
        }
    }
    out
}

fn find_matching_brace(bytes: &[u8], open: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (i, &b) in bytes.iter().enumerate().skip(open) {
        match b {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
    }
    None
}

fn split_top_level_commas(s: &str, start: usize, end: usize) -> Vec<(usize, &str)> {
    let bytes = s.as_bytes();
    let mut depth = 0usize;
    let mut seg_start = start;
    let mut out = Vec::new();
    for (i, &b) in bytes.iter().enumerate().take(end).skip(start) {
        match b {
            b'{' => depth += 1,
            b'}' => depth = depth.saturating_sub(1),
            b',' if depth == 0 => {
                out.push((seg_start, &s[seg_start..i]));
                seg_start = i + 1;
            }
            _ => {}
        }
    }
    if seg_start < end {
        out.push((seg_start, &s[seg_start..end]));
    }
    out
}

fn leading_ident(s: &str) -> Option<&str> {
    let s = s.trim_start();
    let end = s.bytes().take_while(|b| is_ident_byte(*b)).count();
    (end > 0).then_some(&s[..end])
}
