//! 服务商端点拼接、预设匹配、基址校验与 URL 凭据脱敏单元测试。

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
