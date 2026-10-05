//! Rust 源码轻量词法裁剪：去除注释与字符串内容、跳过 `#[cfg(test)]` 项并提取 `crate::` 顶层引用。

pub(super) fn is_ident_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

pub(super) fn is_cfg_test_attr(trimmed: &str) -> bool {
    let compact: String = trimmed.chars().filter(|c| !c.is_whitespace()).collect();
    compact == "#[cfg(test)]"
}

pub(super) fn contains_token_left_bound(line: &str, token: &str) -> bool {
    let bytes = line.as_bytes();
    let mut start = 0;
    while let Some(pos) = line[start..].find(token) {
        let abs = start + pos;
        if abs == 0 || !is_ident_byte(bytes[abs - 1]) {
            return true;
        }
        start = abs + 1;
    }
    false
}

pub(super) fn contains_ident(haystack: &str, ident: &str) -> bool {
    let bytes = haystack.as_bytes();
    let mut start = 0;
    while let Some(pos) = haystack[start..].find(ident) {
        let abs = start + pos;
        let end = abs + ident.len();
        let left_ok = abs == 0 || !is_ident_byte(bytes[abs - 1]);
        let right_ok = end == bytes.len() || !is_ident_byte(bytes[end]);
        if left_ok && right_ok {
            return true;
        }
        start = abs + 1;
    }
    false
}

/// 去掉注释并跳过 `#[cfg(test)]` 修饰的整个项（支持块/分号/中间属性），保留原始 1-based 行号。
pub(super) fn non_test_code_lines(src: &str) -> Vec<(usize, String)> {
    let cleaned = strip_rust_comments(src);
    let mut out = Vec::new();
    let mut pending_cfg_test = false;
    let mut skip_brace_depth = 0usize;

    for (idx, line) in cleaned.lines().enumerate() {
        let trimmed = line.trim();
        if skip_brace_depth > 0 {
            update_brace_depth(trimmed, &mut skip_brace_depth);
            continue;
        }
        if is_cfg_test_attr(trimmed) {
            pending_cfg_test = true;
            continue;
        }
        if pending_cfg_test {
            if trimmed.is_empty() || trimmed.starts_with("#[") {
                continue;
            }
            if trimmed.contains('{') {
                pending_cfg_test = false;
                update_brace_depth(trimmed, &mut skip_brace_depth);
                continue;
            }
            if trimmed.ends_with(';') {
                pending_cfg_test = false;
            }
            continue;
        }
        out.push((idx + 1, line.to_string()));
    }
    out
}

fn update_brace_depth(line: &str, depth: &mut usize) {
    for ch in line.chars() {
        match ch {
            '{' => *depth += 1,
            '}' => *depth = depth.saturating_sub(1),
            _ => {}
        }
    }
}

/// 去除 `//` 行注释与嵌套 `/* ... */` 块注释，并把字符串/字符字面量内容替换为空格，保留换行数。
pub(super) fn strip_rust_comments(src: &str) -> String {
    let bytes = src.as_bytes();
    let n = bytes.len();
    let mut out = String::with_capacity(n);
    let mut i = 0usize;
    let mut block_depth = 0usize;

    while i < n {
        if block_depth > 0 {
            if i + 1 < n && bytes[i] == b'/' && bytes[i + 1] == b'*' {
                block_depth += 1;
                i += 2;
            } else if i + 1 < n && bytes[i] == b'*' && bytes[i + 1] == b'/' {
                block_depth -= 1;
                i += 2;
            } else {
                if bytes[i] == b'\n' {
                    out.push('\n');
                }
                i += 1;
            }
            continue;
        }
        if i + 1 < n && bytes[i] == b'/' && bytes[i + 1] == b'/' {
            while i < n && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if i + 1 < n && bytes[i] == b'/' && bytes[i + 1] == b'*' {
            block_depth = 1;
            i += 2;
            continue;
        }
        if let Some(end) = scan_raw_string(bytes, i) {
            for &b in &bytes[i..end] {
                out.push(if b == b'\n' { '\n' } else { ' ' });
            }
            i = end;
            continue;
        }
        if bytes[i] == b'"' && (i == 0 || bytes[i - 1] != b'\'') {
            i = skip_quoted_string(bytes, i, &mut out);
            continue;
        }
        if bytes[i] == b'\''
            && let Some(end) = scan_char_literal(bytes, i)
        {
            out.push_str("' '");
            i = end;
            continue;
        }
        let ch = src[i..].chars().next().unwrap_or('\0');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn skip_quoted_string(bytes: &[u8], start: usize, out: &mut String) -> usize {
    let n = bytes.len();
    out.push('"');
    let mut i = start + 1;
    while i < n {
        let b = bytes[i];
        if b == b'\\' && i + 1 < n {
            if bytes[i + 1] == b'\n' {
                out.push('\n');
            }
            i += 2;
            continue;
        }
        i += 1;
        if b == b'"' {
            out.push('"');
            break;
        }
        out.push(if b == b'\n' { '\n' } else { ' ' });
    }
    i
}

fn scan_raw_string(bytes: &[u8], i: usize) -> Option<usize> {
    let start = if bytes[i] == b'b' && i + 1 < bytes.len() && bytes[i + 1] == b'r' {
        i + 2
    } else if bytes[i] == b'r' {
        i + 1
    } else {
        return None;
    };
    if i > 0 && is_ident_byte(bytes[i - 1]) {
        return None;
    }
    let mut j = start;
    while j < bytes.len() && bytes[j] == b'#' {
        j += 1;
    }
    if j >= bytes.len() || bytes[j] != b'"' {
        return None;
    }
    let hashes = j - start;
    j += 1;
    while j < bytes.len() {
        if bytes[j] == b'"' {
            let mut k = 0;
            while k < hashes && j + 1 + k < bytes.len() && bytes[j + 1 + k] == b'#' {
                k += 1;
            }
            if k == hashes {
                return Some(j + 1 + hashes);
            }
        }
        j += 1;
    }
    Some(bytes.len())
}

fn scan_char_literal(bytes: &[u8], i: usize) -> Option<usize> {
    if i + 2 >= bytes.len() {
        return None;
    }
    if bytes[i + 1] == b'\\' {
        let mut j = i + 3;
        while j < bytes.len() && bytes[j] != b'\'' && bytes[j] != b'\n' && j - i <= 10 {
            j += 1;
        }
        return (j < bytes.len() && bytes[j] == b'\'').then_some(j + 1);
    }
    (bytes[i + 1] != b'\'' && bytes[i + 1] != b'\n' && bytes[i + 2] == b'\'').then_some(i + 3)
}

/// 从非测试代码行提取全部 `crate::` 顶层模块引用：`(行号, 顶层模块, 完整片段)`。
pub(super) fn extract_crate_refs(lines: &[(usize, String)]) -> Vec<(usize, String, String)> {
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
