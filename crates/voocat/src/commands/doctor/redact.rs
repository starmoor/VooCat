//! 排障快照脱敏器：清除 API 密钥、Bearer token、`api_key` 键值对、URL 凭证与用户主目录路径。

/// 仅保留 `scheme://host[:port]` 并清除 userinfo、路径与查询参数中的敏感信息。
pub(super) fn redact_base_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let Some((scheme, rest)) = trimmed.split_once("://") else {
        return Some("<redacted>".to_string());
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host_port = authority.rsplit_once('@').map_or(authority, |(_, hp)| hp);
    if scheme.is_empty() || host_port.is_empty() {
        return Some("<redacted>".to_string());
    }
    Some(redact_line(&format!("{scheme}://{host_port}")))
}

/// 逐行脱敏：清除 API 密钥、Bearer token、`api_key` 键值对、URL 凭证与用户主目录路径。
pub(super) fn redact_line(raw: &str) -> String {
    let s = crate::crash::sanitize_payload(raw, 4096);
    let s = redact_bearer(&s);
    let s = redact_sk(&s);
    let s = redact_key_assignments(&s);
    let s = redact_windows_user_paths(&s);
    redact_unix_user_paths(&s)
}

fn is_token_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b'+' | b'/' | b'=')
}

fn redact_bearer(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes.len().saturating_sub(i) >= 7 && bytes[i..i + 6].eq_ignore_ascii_case(b"bearer") {
            let mut j = i + 6;
            while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            if j > i + 6 && j < bytes.len() && is_token_byte(bytes[j]) {
                let mut end = j;
                while end < bytes.len() && is_token_byte(bytes[end]) {
                    end += 1;
                }
                out.push_str("Bearer <redacted>");
                i = end;
                continue;
            }
        }
        let Some(ch) = s[i..].chars().next() else {
            break;
        };
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn redact_sk(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < bytes.len() {
        let boundary = i == 0 || !bytes[i - 1].is_ascii_alphanumeric();
        if boundary
            && bytes.len().saturating_sub(i) >= 7
            && bytes[i..i + 3].eq_ignore_ascii_case(b"sk-")
        {
            let mut end = i + 3;
            while end < bytes.len()
                && (bytes[end].is_ascii_alphanumeric() || matches!(bytes[end], b'_' | b'-'))
            {
                end += 1;
            }
            if end - (i + 3) >= 4 {
                out.push_str("sk-<redacted>");
                i = end;
                continue;
            }
        }
        let Some(ch) = s[i..].chars().next() else {
            break;
        };
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn redact_key_assignments(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < bytes.len() {
        let matched = ["api_key", "api-key", "apikey"]
            .into_iter()
            .find(|kw| {
                bytes.len().saturating_sub(i) >= kw.len()
                    && bytes[i..i + kw.len()].eq_ignore_ascii_case(kw.as_bytes())
            })
            .map(str::len);
        if let Some(kw_len) = matched {
            let mut j = i + kw_len;
            if j < bytes.len() && matches!(bytes[j], b'"' | b'\'') {
                j += 1;
            }
            while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            if j < bytes.len() && matches!(bytes[j], b'=' | b':') {
                j += 1;
                while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                    j += 1;
                }
                if j < bytes.len() && matches!(bytes[j], b'"' | b'\'') {
                    let quote = bytes[j];
                    j += 1;
                    while j < bytes.len() && bytes[j] != quote {
                        j += 1;
                    }
                    if j < bytes.len() {
                        j += 1;
                    }
                } else {
                    while j < bytes.len()
                        && !bytes[j].is_ascii_whitespace()
                        && !matches!(bytes[j], b',' | b'}' | b']' | b';' | b'"' | b'\'')
                    {
                        j += 1;
                    }
                }
                if out.ends_with('"') || out.ends_with('\'') {
                    out.pop();
                }
                out.push_str("<redacted>");
                i = j;
                continue;
            }
            out.push_str("<redacted>");
            i += kw_len;
            continue;
        }
        let Some(ch) = s[i..].chars().next() else {
            break;
        };
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn is_path_stop(b: u8) -> bool {
    b.is_ascii_whitespace()
        || matches!(
            b,
            b'\\' | b'/' | b'"' | b'\'' | b',' | b';' | b')' | b']' | b'}'
        )
}

fn redact_windows_user_paths(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < bytes.len() {
        let match_len = if bytes.len().saturating_sub(i) >= 9
            && bytes[i].is_ascii_alphabetic()
            && bytes[i + 1] == b':'
            && matches!(bytes[i + 2], b'\\' | b'/')
            && bytes[i + 3..i + 8].eq_ignore_ascii_case(b"users")
            && matches!(bytes[i + 8], b'\\' | b'/')
        {
            Some(9)
        } else if bytes.len().saturating_sub(i) >= 11
            && bytes[i].is_ascii_alphabetic()
            && bytes[i + 1] == b':'
            && &bytes[i + 2..i + 4] == b"\\\\"
            && bytes[i + 4..i + 9].eq_ignore_ascii_case(b"users")
            && &bytes[i + 9..i + 11] == b"\\\\"
        {
            Some(11)
        } else {
            None
        };
        if let Some(prefix) = match_len {
            let mut end = i + prefix;
            while end < bytes.len() && !is_path_stop(bytes[end]) {
                end += 1;
            }
            out.push_str("<USER_HOME>");
            i = end;
            continue;
        }
        let Some(ch) = s[i..].chars().next() else {
            break;
        };
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn redact_unix_user_paths(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < bytes.len() {
        let prefix = if bytes.len().saturating_sub(i) >= 7
            && bytes[i..i + 7].eq_ignore_ascii_case(b"/users/")
        {
            Some(7)
        } else if bytes.len().saturating_sub(i) >= 6
            && bytes[i..i + 6].eq_ignore_ascii_case(b"/home/")
        {
            Some(6)
        } else {
            None
        };
        if let Some(plen) = prefix {
            let mut end = i + plen;
            while end < bytes.len() && !is_path_stop(bytes[end]) {
                end += 1;
            }
            if end > i + plen {
                out.push_str("<USER_HOME>");
                i = end;
                continue;
            }
        }
        let Some(ch) = s[i..].chars().next() else {
            break;
        };
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}
