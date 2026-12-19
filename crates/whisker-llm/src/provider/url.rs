//! 服务商基址校验、规范化与日志/展示级 URL 凭据脱敏辅助。

/// 将自由文本中所有 URL 的 `userinfo@` 段替换为 `<redacted>`，遇到路径、查询、锚点、空白或常见分隔符即中止。
pub(crate) fn redact_urls_in_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut cur = 0;
    while let Some(rel) = s[cur..].find("://") {
        let body = cur + rel + 3;
        out.push_str(&s[cur..body]);
        let mut last_at = None;
        for (off, ch) in s[body..].char_indices() {
            if ch == '@' {
                last_at = Some(body + off);
                continue;
            }
            if ch.is_whitespace()
                || matches!(
                    ch,
                    '/' | '?' | '#' | '"' | '\'' | ')' | ']' | '}' | ',' | ';' | '<' | '>'
                )
            {
                break;
            }
        }
        if let Some(at_idx) = last_at
            && at_idx > body
        {
            out.push_str("<redacted>");
            cur = at_idx;
        } else {
            cur = body;
        }
    }
    out.push_str(&s[cur..]);
    out
}

/// 对单个 URL 做展示级脱敏：隐藏 `scheme://` 后至 `@` 的 `userinfo`（遇 `/`、`?`、`#` 提前中止），并将非空 `?query` 打码为 `?<redacted>`。
pub fn redact_url_for_display(raw: &str) -> String {
    let masked = if let Some(rel) = raw.find("://") {
        let body = rel + 3;
        let mut last_at = None;
        for (off, ch) in raw[body..].char_indices() {
            if ch == '@' {
                last_at = Some(body + off);
            } else if matches!(ch, '/' | '?' | '#') {
                break;
            }
        }
        if let Some(at_idx) = last_at
            && at_idx > body
        {
            format!("{}<redacted>{}", &raw[..body], &raw[at_idx..])
        } else {
            raw.to_string()
        }
    } else {
        raw.to_string()
    };
    if let Some(q) = masked.find('?')
        && !masked[..q].contains('#')
    {
        let rest = &masked[q + 1..];
        let (q_len, frag) = match rest.find('#') {
            Some(h) => (h, &rest[h..]),
            None => (rest.len(), ""),
        };
        if q_len > 0 {
            return format!("{}?<redacted>{frag}", &masked[..q]);
        }
    }
    masked
}

/// 校验并规范化基址：去掉首尾空白与末尾斜杠。写得不对在这里就说清楚是哪里不对，
/// 留到请求时才报，日志里只有一句看不出原因的网络错误。
/// 明文的 `http://` 是允许的：自建的本地兼容服务多半是它。
pub fn parse_base_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    let bad = |what: &str| format!("base_url {what}：{}", redact_url_for_display(trimmed));
    let lower = trimmed.get(..8).unwrap_or_default();
    let (scheme, rest) = if lower.eq_ignore_ascii_case("https://") {
        ("https", &trimmed[8..])
    } else if trimmed
        .get(..7)
        .is_some_and(|p| p.eq_ignore_ascii_case("http://"))
    {
        ("http", &trimmed[7..])
    } else {
        return Err(bad("要以 http:// 或 https:// 开头"));
    };
    if rest.is_empty() || rest.starts_with('/') {
        return Err(bad("缺主机名"));
    }
    // 主机到第一个斜杠为止。`user:pass@host` 里的凭据不是主机的一部分。
    let host = rest
        .split('/')
        .next()
        .unwrap_or("")
        .rsplit('@')
        .next()
        .unwrap_or("");
    if host.is_empty() {
        return Err(bad("缺主机名"));
    }
    if rest.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(bad("里有空白或控制字符"));
    }
    // 基址后面还要接 chat/completions 与 models，带了查询串或锚点接上去就不成地址了。
    if rest.contains(['?', '#']) {
        return Err(bad("不能带 ? 或 #，路径由程序接在后面"));
    }
    // 非 ASCII 的主机名要先转成 punycode 才请求得了。这里不替用户转，直接指出来。
    if !host
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':' | '[' | ']' | '_'))
    {
        return Err(bad("的主机名里有不该有的字符"));
    }
    Ok(format!("{scheme}://{}", rest.trim_end_matches('/')))
}
