//! 崩溃报告正文的提取、控制字符转义、密钥脱敏与长度截断。

/// 单个崩溃报告里 panic 正文最大字符数，防异常大对象写爆磁盘。
pub(super) const MAX_PAYLOAD_CHARS: usize = 2048;

pub(super) fn extract_payload(info: &std::panic::PanicHookInfo<'_>) -> String {
    let raw = if let Some(s) = info.payload().downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = info.payload().downcast_ref::<String>() {
        s.clone()
    } else {
        "non-string panic payload".to_string()
    };
    sanitize_payload(&raw, MAX_PAYLOAD_CHARS)
}

/// 转义控制字符防止日志注入，遮蔽常见密钥前缀，并按字符数截断。
pub fn sanitize_payload(s: &str, limit: usize) -> String {
    let redacted = redact_secrets(s);
    let mut out = String::new();
    for (i, ch) in redacted.chars().enumerate() {
        if i >= limit {
            out.push_str("...(truncated)");
            break;
        }
        match ch {
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

fn mask_url_userinfo(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut cur = 0;
    while let Some(rel) = input[cur..].find("://") {
        let body = cur + rel + 3;
        out.push_str(&input[cur..body]);
        let mut at = None;
        for (off, ch) in input[body..].char_indices() {
            if ch == '@' {
                at = Some(body + off);
                continue;
            }
            if ch.is_whitespace()
                || matches!(
                    ch,
                    '/' | '?' | '#' | '"' | '\'' | ')' | ',' | ';' | '<' | '>'
                )
            {
                break;
            }
        }
        if let Some(at_idx) = at
            && at_idx > body
        {
            out.push_str("***");
            cur = at_idx;
        } else {
            cur = body;
        }
    }
    out.push_str(&input[cur..]);
    out
}

fn zhipu_key_len(rest: &str) -> Option<usize> {
    let bytes = rest.as_bytes();
    let left = bytes.iter().take_while(|b| b.is_ascii_hexdigit()).count();
    if left < 20 || bytes.get(left) != Some(&b'.') {
        return None;
    }
    let right = bytes[left + 1..]
        .iter()
        .take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        .count();
    (right >= 8).then_some(left + 1 + right)
}

fn redact_secrets(input: &str) -> String {
    let masked = mask_url_userinfo(input);
    let mut out = String::with_capacity(masked.len());
    let mut rest = masked.as_str();
    let mut prev_boundary = true;
    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix("sk-") {
            let take = after
                .bytes()
                .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_' || *b == b'-')
                .count();
            if take >= 8 {
                out.push_str("sk-***");
                rest = &after[take..];
                prev_boundary = false;
                continue;
            }
        }
        if let Some(after) = rest.strip_prefix("Bearer ") {
            let take = after
                .bytes()
                .take_while(|b| !b.is_ascii_whitespace() && *b != b'"' && *b != b'\'')
                .count();
            if take >= 8 {
                out.push_str("Bearer ***");
                rest = &after[take..];
                prev_boundary = false;
                continue;
            }
        }
        if prev_boundary
            && rest.as_bytes()[0].is_ascii_hexdigit()
            && let Some(len) = zhipu_key_len(rest)
        {
            out.push_str("***");
            rest = &rest[len..];
            prev_boundary = false;
            continue;
        }
        let Some(ch) = rest.chars().next() else {
            break;
        };
        out.push(ch);
        prev_boundary = !(ch.is_ascii_alphanumeric() || ch == '_' || ch == '-');
        rest = &rest[ch.len_utf8()..];
    }
    out
}
