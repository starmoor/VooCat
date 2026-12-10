//! 凭据脱敏与单行日志截断辅助：对密钥、Bearer/Basic 头、URL userinfo 与独立令牌先脱敏再按字边界截断。

const MIN_SECRET_LEN: usize = 4;
pub(super) const REDACTED: &str = "<redacted>";

const AUTH_SCHEMES: [&str; 2] = ["bearer", "basic"];
const SECRET_KEYS: [&str; 22] = [
    "proxy-authorization",
    "anthropic-api-key",
    "x-goog-api-key",
    "openai_api_key",
    "zhipu_api_key",
    "authorization",
    "refresh_token",
    "refresh-token",
    "client_secret",
    "client-secret",
    "access_token",
    "access-token",
    "secret_key",
    "secret-key",
    "x-api-key",
    "password",
    "api_key",
    "api-key",
    "apikey",
    "passwd",
    "secret",
    "token",
];

/// 清洗控制字符、合并空白、脱敏凭据并在字边界截断，同时转义双引号以保持单行可读。
pub(in crate::runtime::brain) fn sanitize(raw: &str, secret: &str, cap: usize) -> String {
    sanitize_plain(raw, secret, cap).replace('"', "\\\"")
}

/// 清洗并脱敏错误文本（保留双引号，供已有日志语句复用）。
pub(in crate::runtime::brain) fn sanitize_plain(raw: &str, secret: &str, cap: usize) -> String {
    let pre = if secret.len() >= MIN_SECRET_LEN {
        raw.replace(secret, REDACTED)
    } else {
        raw.to_string()
    };
    let mut s = crate::reminders::clean_text(&pre);
    let clean_secret = crate::reminders::clean_text(secret);
    if clean_secret.len() >= MIN_SECRET_LEN {
        s = s.replace(&clean_secret, REDACTED);
    }
    s = mask_url_userinfo(&s);
    s = mask_auth_and_kv(&s);
    s = mask_standalone_tokens(&s);
    truncate_with_ellipsis(&s, cap)
}

fn is_word_boundary_before(s: &str, idx: usize) -> bool {
    match s[..idx].bytes().next_back() {
        None => true,
        Some(b) => !(b.is_ascii_alphanumeric() || b == b'_' || b == b'-'),
    }
}

fn starts_with_ignore_ascii_case(s: &str, pat: &str) -> bool {
    s.len() >= pat.len()
        && s.is_char_boundary(pat.len())
        && s[..pat.len()].eq_ignore_ascii_case(pat)
}

fn skip_spaces(s: &str, mut i: usize) -> usize {
    let bytes = s.as_bytes();
    while i < bytes.len() && bytes[i] == b' ' {
        i += 1;
    }
    i
}

fn scan_unquoted_value(s: &str, start: usize) -> usize {
    let bytes = s.as_bytes();
    for (off, ch) in s[start..].char_indices() {
        let escaped_quote = ch == '\\' && matches!(bytes.get(start + off + 1), Some(b'"' | b'\''));
        if escaped_quote
            || ch.is_whitespace()
            || matches!(
                ch,
                ',' | ';' | '&' | ')' | ']' | '}' | '"' | '\'' | '<' | '>' | '，' | '。' | '；'
            )
        {
            return start + off;
        }
    }
    s.len()
}

fn scan_quoted_end(s: &str, start: usize, quote: u8, escaped_delim: bool) -> (usize, usize) {
    let bytes = s.as_bytes();
    let mut j = start;
    while j < bytes.len() {
        if bytes[j] == b'\\' {
            if escaped_delim && bytes.get(j + 1) == Some(&quote) {
                return (j, j + 2);
            }
            j += 1;
            if j < bytes.len() {
                j += s[j..].chars().next().map_or(0, char::len_utf8);
            }
            continue;
        }
        if bytes[j] == quote {
            return (j, j + 1);
        }
        j += s[j..].chars().next().map_or(1, char::len_utf8);
    }
    (s.len(), s.len())
}

fn scan_value_span(s: &str, i: usize, allow_scheme: bool) -> Option<(usize, usize, usize)> {
    let bytes = s.as_bytes();
    if i >= bytes.len() {
        return None;
    }
    let (quote, escaped_delim, mut val_start) =
        if bytes[i] == b'\\' && matches!(bytes.get(i + 1), Some(b'"' | b'\'')) {
            (Some(bytes[i + 1]), true, i + 2)
        } else if matches!(bytes[i], b'"' | b'\'') {
            (Some(bytes[i]), false, i + 1)
        } else {
            (None, false, i)
        };
    if allow_scheme {
        val_start = skip_spaces(s, val_start);
        for scheme in AUTH_SCHEMES {
            if starts_with_ignore_ascii_case(&s[val_start..], scheme) {
                let after = val_start + scheme.len();
                let next = skip_spaces(s, after);
                if next > after {
                    val_start = next;
                    break;
                }
            }
        }
    }
    let (val_end, after) = if let Some(q) = quote {
        scan_quoted_end(s, val_start, q, escaped_delim)
    } else {
        let end = scan_unquoted_value(s, val_start);
        (end, end)
    };
    (val_end > val_start && &s[val_start..val_end] != REDACTED)
        .then_some((val_start, val_end, after))
}

fn mask_url_userinfo(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut cur = 0;
    while let Some(rel) = s[cur..].find("://") {
        let body = cur + rel + 3;
        out.push_str(&s[cur..body]);
        let mut at = None;
        for (off, ch) in s[body..].char_indices() {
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
            out.push_str(REDACTED);
            cur = at_idx;
        } else {
            cur = body;
        }
    }
    out.push_str(&s[cur..]);
    out
}

fn mask_auth_and_kv(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < bytes.len() {
        let ch = s[i..].chars().next().unwrap();
        if !is_word_boundary_before(s, i) || !ch.is_ascii_alphabetic() {
            out.push(ch);
            i += ch.len_utf8();
            continue;
        }
        if let Some(next) = try_mask_kv(s, i, &mut out).or_else(|| try_mask_scheme(s, i, &mut out))
        {
            i = next;
            continue;
        }
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn try_mask_kv(s: &str, i: usize, out: &mut String) -> Option<usize> {
    let bytes = s.as_bytes();
    let key = SECRET_KEYS
        .iter()
        .copied()
        .find(|k| starts_with_ignore_ascii_case(&s[i..], k))?;
    let mut p = i + key.len();
    if bytes.get(p) == Some(&b'\\') && matches!(bytes.get(p + 1), Some(b'"' | b'\'')) {
        p += 2;
    } else if matches!(bytes.get(p), Some(b'"' | b'\'')) {
        p += 1;
    }
    p = skip_spaces(s, p);
    if p >= bytes.len() || !matches!(bytes[p], b':' | b'=') {
        return None;
    }
    p = skip_spaces(s, p + 1);
    let allow_scheme = key.ends_with("authorization");
    let (val_start, val_end, after) = scan_value_span(s, p, allow_scheme)?;
    out.push_str(&s[i..val_start]);
    out.push_str(REDACTED);
    out.push_str(&s[val_end..after]);
    Some(after)
}

fn try_mask_scheme(s: &str, i: usize, out: &mut String) -> Option<usize> {
    let scheme = AUTH_SCHEMES
        .iter()
        .copied()
        .find(|sc| starts_with_ignore_ascii_case(&s[i..], sc))?;
    let after_scheme = i + scheme.len();
    let p = skip_spaces(s, after_scheme);
    if p == after_scheme {
        return None;
    }
    let (val_start, val_end, after) = scan_value_span(s, p, false)?;
    out.push_str(&s[i..val_start]);
    out.push_str(REDACTED);
    out.push_str(&s[val_end..after]);
    Some(after)
}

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

fn mask_standalone_tokens(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < bytes.len() {
        let ch = s[i..].chars().next().unwrap();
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

fn truncate_with_ellipsis(s: &str, cap: usize) -> String {
    match s.char_indices().nth(cap) {
        None => s.to_string(),
        Some((idx, _)) => format!("{}…", &s[..idx]),
    }
}
