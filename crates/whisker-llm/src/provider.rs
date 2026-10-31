//! 服务商预设与配置。支持 OpenAI 兼容与 Anthropic Messages 协议端点，按 `base_url` 自动识别并拼接。

use serde::{Deserialize, Serialize};

/// DeepSeek 的 OpenAI 兼容地址。
pub const DEEPSEEK_URL: &str = "https://api.deepseek.com";
/// 智谱 GLM 的 OpenAI 兼容地址。
pub const GLM_URL: &str = "https://open.bigmodel.cn/api/paas/v4";

/// 两家预设的默认模型。2026-12-15 查自各家文档，模型迭代快，设置里可改。
pub const DEEPSEEK_DEFAULT_MODEL: &str = "deepseek-flash";
/// GLM 默认用旗舰，能力最全；想省额度可以换成免费的 `glm-4.7-flash`。
pub const GLM_DEFAULT_MODEL: &str = "glm-5.4";

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Provider {
    /// `deepseek`、`glm`，或用户自定义的名字。
    pub name: String,
    /// 不带末尾斜杠的基址。
    pub base_url: String,
    pub api_key: String,
    pub model: String,
    /// 附加到请求体最外层的字段，比如 DeepSeek 的 `thinking`、GLM 的 `tool_stream`。
    #[serde(default, skip_serializing_if = "serde_json::Map::is_empty")]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

impl std::fmt::Debug for Provider {
    /// 手写 Debug 把 key 打码。配置对象顺手 `{:?}` 进日志，key 就跟着出去了。
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Provider")
            .field("name", &self.name)
            .field("base_url", &redact_url_for_display(&self.base_url))
            .field("api_key", &"<隐去>")
            .field("model", &self.model)
            .field("extra", &self.extra)
            .finish()
    }
}

impl Provider {
    pub fn deepseek(api_key: impl Into<String>) -> Provider {
        Provider {
            name: "deepseek".into(),
            base_url: DEEPSEEK_URL.into(),
            api_key: api_key.into(),
            model: DEEPSEEK_DEFAULT_MODEL.into(),
            extra: serde_json::Map::new(),
        }
    }

    pub fn glm(api_key: impl Into<String>) -> Provider {
        let mut extra = serde_json::Map::new();
        // GLM 要显式打开，工具调用的参数才会随流下发。
        extra.insert("tool_stream".into(), serde_json::Value::Bool(true));
        Provider {
            name: "glm".into(),
            base_url: GLM_URL.into(),
            api_key: api_key.into(),
            model: GLM_DEFAULT_MODEL.into(),
            extra,
        }
    }

    /// 按名字取预设。名字不分大小写。
    pub fn preset(name: &str, api_key: &str) -> Option<Provider> {
        match name.trim().to_ascii_lowercase().as_str() {
            "deepseek" => Some(Provider::deepseek(api_key)),
            "glm" | "zhipu" | "bigmodel" => Some(Provider::glm(api_key)),
            _ => None,
        }
    }

    /// 基址补上路径。有的服务商地址自带 `/v1`，有的不带，两种写法都要能用。
    pub fn endpoint(&self, path: &str) -> String {
        format!(
            "{}/{}",
            self.base_url.trim_end_matches('/'),
            path.trim_start_matches('/')
        )
    }

    /// 判断当前 `base_url` 是否为 Anthropic Messages 协议端点（如 `/api/anthropic` 或 `/v1/messages`）。
    pub fn is_anthropic_endpoint(&self) -> bool {
        let lower = self.base_url.trim_end_matches('/').to_ascii_lowercase();
        lower.contains("/anthropic")
            || lower.ends_with("/v1/messages")
            || lower.ends_with("/messages")
    }

    pub fn chat_url(&self) -> String {
        let base = self.base_url.trim_end_matches('/');
        let lower = base.to_ascii_lowercase();
        if self.is_anthropic_endpoint() {
            if lower.ends_with("/messages") {
                return base.to_string();
            }
            return if lower.ends_with("/v1") {
                format!("{base}/messages")
            } else {
                format!("{base}/v1/messages")
            };
        }
        if lower.ends_with("/chat/completions") {
            return base.to_string();
        }
        self.endpoint("chat/completions")
    }

    pub fn models_url(&self) -> String {
        let base = self.base_url.trim_end_matches('/');
        let lower = base.to_ascii_lowercase();
        if self.is_anthropic_endpoint() {
            let root = if lower.ends_with("/v1/messages") {
                &base[..base.len() - "/v1/messages".len()]
            } else if lower.ends_with("/messages") {
                &base[..base.len() - "/messages".len()]
            } else {
                base
            };
            return if root.to_ascii_lowercase().ends_with("/v1") {
                format!("{root}/models")
            } else {
                format!("{root}/v1/models")
            };
        }
        if lower.ends_with("/chat/completions") {
            let root = &base[..base.len() - "/chat/completions".len()];
            return format!("{root}/models");
        }
        self.endpoint("models")
    }

    /// 判断当前配置是否指向智谱 GLM 系列（按服务商名、域名或模型前缀识别）。
    pub fn is_glm_family(&self) -> bool {
        let name = self.name.trim().to_ascii_lowercase();
        let url = self.base_url.to_ascii_lowercase();
        let model = self.model.trim().to_ascii_lowercase();
        matches!(name.as_str(), "glm" | "zhipu" | "bigmodel")
            || url.contains("bigmodel.cn")
            || url.contains("z.ai")
            || model.starts_with("glm-")
    }

    /// GLM-5.3 / GLM-5.4 为强制思考模型（默认 `reasoning_effort = "max"`），传 `thinking.disabled` 会返回 400/1210。
    pub fn is_forced_thinking_glm(&self) -> bool {
        if !self.is_glm_family() {
            return false;
        }
        let m = self.model.trim().to_ascii_lowercase();
        m.starts_with("glm-5.3") || m.starts_with("glm-5.4")
    }

    /// 较早的可开关思考 GLM 模型（GLM-4.5~4.7 / GLM-5.0~5.2 / GLM-5-Turbo / GLM-5V）。
    pub fn is_switchable_thinking_glm(&self) -> bool {
        if !self.is_glm_family() || self.is_forced_thinking_glm() {
            return false;
        }
        let m = self.model.trim().to_ascii_lowercase();
        m.starts_with("glm-4.5")
            || m.starts_with("glm-4.6")
            || m.starts_with("glm-4.7")
            || m == "glm-5"
            || m.starts_with("glm-5.")
            || m.starts_with("glm-5-")
            || m.starts_with("glm-5v")
    }

    /// 为桌宠短对话注入低延迟默认思考参数；用户已在 `extra` 显式配置时完全尊重 `extra`。
    pub(crate) fn apply_default_latency_params(&self, body: &mut serde_json::Value) {
        if self.extra.contains_key("thinking") {
            return;
        }
        if self.is_forced_thinking_glm() {
            body["thinking"] = serde_json::json!({"type": "enabled"});
            if !self.extra.contains_key("reasoning_effort") {
                body["reasoning_effort"] = serde_json::Value::String("low".into());
            }
        } else if self.is_switchable_thinking_glm() {
            body["thinking"] = serde_json::json!({"type": "disabled"});
        }
    }
}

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoints_handle_trailing_slashes_and_protocols() {
        let mut p = Provider::deepseek("k");
        assert!(!p.is_anthropic_endpoint());
        assert_eq!(p.chat_url(), format!("{DEEPSEEK_URL}/chat/completions"));
        let host = "http://127.0.0.1:8000";
        p.base_url = format!("{host}/v1/");
        assert_eq!(p.chat_url(), format!("{host}/v1/chat/completions"));
        assert_eq!(p.models_url(), format!("{host}/v1/models"));
        // 用户直接填完整 chat/completions 地址时不重复拼接。
        p.base_url = format!("{host}/v1/chat/completions/");
        assert_eq!(p.chat_url(), format!("{host}/v1/chat/completions"));
        assert_eq!(p.models_url(), format!("{host}/v1/models"));
        // Anthropic 协议端点自动补 /v1/messages 且不重复拼接。
        let mut anth = Provider::glm("k");
        anth.base_url = format!("{host}/api/anthropic");
        assert!(anth.is_anthropic_endpoint());
        assert_eq!(anth.chat_url(), format!("{host}/api/anthropic/v1/messages"));
        assert_eq!(anth.models_url(), format!("{host}/api/anthropic/v1/models"));
        anth.base_url = format!("{host}/api/anthropic/v1/");
        assert_eq!(anth.chat_url(), format!("{host}/api/anthropic/v1/messages"));
        anth.base_url = format!("{host}/api/anthropic/v1/messages");
        assert_eq!(anth.chat_url(), format!("{host}/api/anthropic/v1/messages"));
        assert_eq!(anth.models_url(), format!("{host}/api/anthropic/v1/models"));
    }

    #[test]
    fn debug_never_shows_the_key() {
        let p = Provider::glm("sk-secret-123");
        let text = format!("{p:?} {p:#?}");
        assert!(!text.contains("sk-secret"), "{text}");
        // 序列化是给配置落盘用的，key 要在。
        assert!(serde_json::to_string(&p).unwrap().contains("sk-secret-123"));
    }

    #[test]
    fn presets_by_name() {
        assert!(Provider::preset("DeepSeek", "k").unwrap().extra.is_empty());
        let glm = Provider::preset("GLM", "k").unwrap();
        assert_eq!(
            glm.extra.get("tool_stream"),
            Some(&serde_json::Value::Bool(true))
        );
        assert!(Provider::preset("nope", "k").is_none());
    }

    #[test]
    fn base_urls_are_validated_and_normalized() {
        // 结尾斜杠与首尾空白都无所谓，规范成不带斜杠的。
        assert_eq!(
            parse_base_url(" https://example.com/v1/ ").unwrap(),
            "https://example.com/v1"
        );
        assert_eq!(
            parse_base_url("https://example.com/v1///").unwrap(),
            "https://example.com/v1"
        );
        // 本地自建的明文服务，含 IPv6 与端口。
        assert_eq!(
            parse_base_url("http://127.0.0.1:8000/v1").unwrap(),
            "http://127.0.0.1:8000/v1"
        );
        assert_eq!(
            parse_base_url("HTTP://[::1]:8000").unwrap(),
            "http://[::1]:8000"
        );
        assert_eq!(
            parse_base_url("https://user:pass@example.com/v1").unwrap(),
            "https://user:pass@example.com/v1"
        );
        // 写错的每一种都指名道姓地说出来。
        let cases = [
            ("example.com", "开头"),
            ("ftp://example.com", "开头"),
            ("https://", "主机名"),
            ("https:///v1", "主机名"),
            ("https://user@", "主机名"),
            ("https://exa mple.com", "空白"),
            ("https://example.com/a\u{1}b", "控制字符"),
            ("https://example.com/v1?key=sk-1", "?"),
            ("https://example.com/v1#frag", "?"),
            ("https://例.com/v1", "主机名里有"),
        ];
        for (raw, expected) in cases {
            let err = parse_base_url(raw).unwrap_err();
            assert!(err.contains(expected), "{raw:?} -> {err}");
            assert!(err.starts_with("base_url "), "{raw:?} -> {err}");
        }
    }

    #[test]
    fn url_display_and_errors_redact_credentials_and_query() {
        let (s, host) = ("https", "api.example.invalid");
        let with_cred = format!("{s}://alice:s3cr3t@{host}/v1?key=tok-999#frag");
        let shown = redact_url_for_display(&with_cred);
        assert_eq!(shown, format!("{s}://<redacted>@{host}/v1?<redacted>#frag"));

        // 多 @ 用户名取最后一个 @，且遇 / ? # 提前中止，不误伤主机名或路径。
        let multi_at = format!("{s}://a@b:p4ss@{host}/v1");
        assert_eq!(
            redact_url_for_display(&multi_at),
            format!("{s}://<redacted>@{host}/v1")
        );
        let q_at = format!("{s}://{host}?a=b@c");
        assert_eq!(
            redact_url_for_display(&q_at),
            format!("{s}://{host}?<redacted>")
        );
        let f_at = format!("{s}://{host}#u@h");
        assert_eq!(redact_url_for_display(&f_at), f_at);
        let p_at = format!("{s}://{host}/@handle");
        assert_eq!(redact_url_for_display(&p_at), p_at);

        // parse_base_url 报错与 Provider::Debug 均不泄露 userinfo 与 query。
        let err = parse_base_url(&with_cred).unwrap_err();
        assert!(
            !err.contains("alice") && !err.contains("s3cr3t") && !err.contains("tok-999"),
            "{err}"
        );
        let bad_scheme = format!("ftp://bob:pw99@{host}/v1");
        let err2 = parse_base_url(&bad_scheme).unwrap_err();
        assert!(!err2.contains("bob") && !err2.contains("pw99"), "{err2}");

        let mut p = Provider::glm("sk-secret-xyz");
        p.base_url = with_cred;
        let dbg = format!("{p:?}");
        for forbidden in ["sk-secret-xyz", "alice", "s3cr3t", "tok-999"] {
            assert!(!dbg.contains(forbidden), "leaked {forbidden} in {dbg}");
        }
    }
}
