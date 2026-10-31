//! 大模型发言请求与响应的日志格式化与凭据脱敏辅助。

use std::fmt::Write;

use whisker_core::{logging::LogLevel, mind::Reason};
use whisker_llm::{ChatOutcome, client::LlmError};

use super::{Ask, clean_speech};

pub(super) const LOG_CAP: usize = 128;
pub(super) const ERR_CAP: usize = 160;
const REQ_CAP: usize = 160;
const RESP_CAP: usize = 200;
const MODEL_CAP: usize = 80;
const MIN_SECRET_LEN: usize = 4;
const REDACTED: &str = "<redacted>";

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

/// 待同步到运行日志与调试窗日志区的单条大模型记录。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::runtime) struct BrainLog {
    pub(in crate::runtime) level: LogLevel,
    pub(in crate::runtime) message: String,
}

pub(super) fn sanitize_model(raw: &str, secret: &str) -> String {
    let cleaned = sanitize_plain(raw, secret, MODEL_CAP);
    if cleaned.is_empty() {
        "-".to_string()
    } else {
        cleaned
    }
}

pub(super) fn format_req(id: u64, model: &str, ask: &Ask, secret: &str) -> BrainLog {
    let message = match ask {
        Ask::Chat { text } => {
            let msg = sanitize(text, secret, REQ_CAP);
            format!("#{id} req chat model={model} msg=\"{msg}\"")
        }
        Ask::React {
            reason, fallback, ..
        } => {
            let tag = reason_tag(reason);
            let fb = sanitize(fallback, secret, REQ_CAP);
            format!("#{id} req react({tag}) model={model} fallback=\"{fb}\"")
        }
    };
    BrainLog {
        level: LogLevel::Info,
        message,
    }
}

pub(super) fn format_resp(
    id: u64,
    model: &str,
    ask: &Ask,
    elapsed_ms: u128,
    result: &Result<ChatOutcome, LlmError>,
    secret: &str,
) -> BrainLog {
    let kind = ask_kind(ask);
    match result {
        Ok(res) => {
            let cleaned = clean_speech(&res.content);
            let status = if !cleaned.is_empty() {
                "ok"
            } else if !res.tool_calls.is_empty() {
                "tool_only"
            } else {
                "empty"
            };
            let fin = sanitize_plain(&res.finish_reason, secret, 32);
            let fin = if fin.is_empty() { "-" } else { fin.as_str() };
            let mut message = format!(
                "#{id} resp {kind} model={model} {elapsed_ms}ms status={status} finish={fin}"
            );
            if status == "empty" {
                let _ = write!(message, " raw_chars={}", res.content.chars().count());
            }
            if !res.tool_calls.is_empty() {
                let names: Vec<_> = res
                    .tool_calls
                    .iter()
                    .map(|c| sanitize_plain(&c.function.name, secret, 64))
                    .collect();
                let _ = write!(message, " tools=[{}]", names.join(","));
            }
            let reasoning_chars = res.reasoning.chars().count();
            if reasoning_chars > 0 {
                let _ = write!(message, " reasoning_chars={reasoning_chars}");
            }
            if !cleaned.is_empty() {
                let text = sanitize(&cleaned, secret, RESP_CAP);
                let _ = write!(message, " text=\"{text}\"");
            }
            BrainLog {
                level: if status == "empty" && matches!(ask, Ask::Chat { .. }) {
                    LogLevel::Warn
                } else {
                    LogLevel::Info
                },
                message,
            }
        }
        Err(e) => {
            let code = match e {
                LlmError::Transport(_) => "transport".to_string(),
                LlmError::Status(s, _) => s.to_string(),
                LlmError::Invalid(_) => "invalid".to_string(),
                LlmError::Stream(_) => "stream".to_string(),
            };
            let err = sanitize(&e.to_string(), secret, ERR_CAP);
            BrainLog {
                level: LogLevel::Warn,
                message: format!(
                    "#{id} resp {kind} model={model} {elapsed_ms}ms status=err({code}) err=\"{err}\""
                ),
            }
        }
    }
}

/// 清洗控制字符、合并空白、脱敏凭据并在字边界截断，同时转义双引号以保持单行可读。
pub(super) fn sanitize(raw: &str, secret: &str, cap: usize) -> String {
    sanitize_plain(raw, secret, cap).replace('"', "\\\"")
}

/// 清洗并脱敏错误文本（保留双引号，供已有日志语句复用）。
pub(super) fn sanitize_plain(raw: &str, secret: &str, cap: usize) -> String {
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

fn ask_kind(ask: &Ask) -> String {
    match ask {
        Ask::Chat { .. } => "chat".to_string(),
        Ask::React { reason, .. } => format!("react({})", reason_tag(reason)),
    }
}

fn reason_tag(reason: &Reason) -> &'static str {
    match reason {
        Reason::Returned { .. } => "returned",
        Reason::WorkStreak { .. } => "work_streak",
        Reason::Resumed { .. } => "resumed",
        Reason::Water => "water",
        Reason::Morning => "morning",
        Reason::Reminder { .. } => "reminder",
        Reason::Hungry => "hungry",
        Reason::Thirsty => "thirsty",
        Reason::Petted { .. } => "petted",
        Reason::Flavor(_) => "flavor",
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_redacts_credentials_and_truncates_after_masking() {
        let secret = "my-custom-key-9876";
        let (scheme, host) = ("https", "api.example.invalid/v1");
        let url_with_cred = format!("{scheme}://alice:hunter2@{host}");
        let url_masked = format!("{scheme}://<redacted>@{host}");
        let raw = format!(
            "k={secret} Bearer tok-bearer-123 Basic dXNlcjpwYXNz Authorization: Bearer tok-auth-456 \"Authorization\": \"Bearer tok-json-789\" x-api-key: xkey-111 api_key=kvkey-222 token=\"tok-333\" password: pw444 {url_with_cred} sk-proj-abcdef123456 0123456789abcdef0123456789abcdef.AbCdEf123456\nline2\u{0007}"
        );
        let out = sanitize(&raw, secret, 400);
        for forbidden in [
            secret,
            "tok-bearer-123",
            "dXNlcjpwYXNz",
            "tok-auth-456",
            "tok-json-789",
            "xkey-111",
            "kvkey-222",
            "tok-333",
            "pw444",
            "alice:hunter2",
            "hunter2",
            "sk-proj-abcdef123456",
            "0123456789abcdef0123456789abcdef",
            "AbCdEf123456",
        ] {
            assert!(!out.contains(forbidden), "leaked {forbidden} in {out}");
        }
        assert!(out.contains(&url_masked), "{out}");
        assert!(
            !out.contains('\n') && !out.contains('\u{0007}') && out.contains("line2"),
            "{out}"
        );

        // 先脱敏再截断：截断边界落在 key 中间时绝不泄漏前半段。
        let cut = sanitize("hi sk-prefixshouldneverleak999", "", 10);
        assert!(!cut.contains("prefix") && cut.ends_with('…'), "{cut}");
        assert_eq!(sanitize_model("  ", secret), "-");
        assert_eq!(sanitize_model(secret, secret), REDACTED);
    }

    #[test]
    fn sanitize_covers_prefixed_keys_escaped_json_tools_and_utf8() {
        let (s, h) = ("https", "api.example.invalid");
        let q_url = format!("{s}://{h}?email=a@b.invalid#tag@c");
        let at_url = format!("{s}://u:p@ss@{h}/v1");
        let raw = format!(
            "x-goog-api-key: gkey-1 anthropic-api-key=akey-2 openai_api_key: okey-3 zhipu_api_key=zkey-4 {{\\\"api_key\\\":\\\"esc-secret-1\\\",\\\"Authorization\\\":\\\"Bearer esc-bearer-2\\\",\\'token\\':\\'esc-tok-3\\'}} SK-UpperCase999 0123456789abcdef0123456789abcdef.AbCd_Ef-12 {q_url} {at_url} secret=\"你好\\中秘\""
        );
        let out = sanitize_plain(&raw, "", 500);
        for bad in [
            "gkey-1",
            "akey-2",
            "okey-3",
            "zkey-4",
            "esc-secret-1",
            "esc-bearer-2",
            "esc-tok-3",
            "SK-UpperCase999",
            "AbCd_Ef-12",
            "u:p@ss",
            "中秘",
        ] {
            assert!(!out.contains(bad), "leaked {bad} in {out}");
        }
        assert!(out.contains(&q_url), "{out}");
        assert!(out.contains(&format!("{s}://<redacted>@{h}/v1")), "{out}");
        // 多字节字符边界截断不 panic。
        for cap in 0..12 {
            let _ = sanitize_plain("秘=\"甲乙\\丙丁\" 尾", "", cap);
        }
        let outcome = ChatOutcome {
            tool_calls: vec![
                whisker_llm::message::ToolCall::new("1", "call_my-secret-9", "{}"),
                whisker_llm::message::ToolCall::new("2", "call:sk-leak12345678", "{}"),
            ],
            ..ChatOutcome::default()
        };
        let log = format_resp(
            1,
            "m",
            &Ask::Chat { text: "hi".into() },
            1,
            &Ok(outcome),
            "my-secret-9",
        );
        assert!(
            !log.message.contains("my-secret-9") && !log.message.contains("sk-leak"),
            "{}",
            log.message
        );
    }
}
