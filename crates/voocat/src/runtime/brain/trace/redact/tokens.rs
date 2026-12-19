//! 独立令牌识别（`sk-`、智谱密钥格式）脱敏与按字符边界省略截断辅助。

use super::{REDACTED, is_word_boundary_before, starts_with_ignore_ascii_case};

fn is_token_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.')
}

fn is_zhipu_key(tok: &str) -> bool {
    let Some((left, right)) = tok.split_once('.') else {
        return false;
    };
    left.len() >= 20
        && left.bytes().all(|b| b.is_ascii_hexdigit())
        && right.len() >= 8
        && right
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

pub(super) fn mask_standalone_tokens(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while let Some(ch) = s[i..].chars().next() {
        if !bytes[i].is_ascii() || !is_token_byte(bytes[i]) || !is_word_boundary_before(s, i) {
            out.push(ch);
            i += ch.len_utf8();
            continue;
        }
        let mut end = i;
        while end < bytes.len() && is_token_byte(bytes[end]) {
            end += 1;
        }
        let mut core = end;
        while core > i && bytes[core - 1] == b'.' {
            core -= 1;
        }
        let tok = &s[i..core];
        if (starts_with_ignore_ascii_case(tok, "sk-") && tok.len() >= 11) || is_zhipu_key(tok) {
            out.push_str(REDACTED);
            out.push_str(&s[core..end]);
        } else {
            out.push_str(&s[i..end]);
        }
        i = end;
    }
    out
}

pub(super) fn truncate_with_ellipsis(s: &str, cap: usize) -> String {
    match s.char_indices().nth(cap) {
        None => s.to_string(),
        Some((idx, _)) => format!("{}…", &s[..idx]),
    }
}
