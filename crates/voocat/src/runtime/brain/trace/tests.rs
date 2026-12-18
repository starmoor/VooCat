//! 大模型日志格式化与凭据脱敏单元测试。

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
    assert_eq!(sanitize_model(secret, secret), redact::REDACTED);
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

#[test]
fn sanitize_handles_empty_utf8_boundaries_and_truncated_kv() {
    assert_eq!(sanitize_plain("", "", 64), "");
    assert_eq!(sanitize("", "", 64), "");
    let pure_utf8 = "喵喵🐾今天心情真不错";
    assert_eq!(sanitize_plain(pure_utf8, "", 64), pure_utf8);

    // 中文/标点紧邻 Authorization、api_key 与独立 token 时均视为合法词边界并完整脱敏。
    let adjacent =
        "请看Authorization: Bearer tok-cn-1，密钥api_key=kv-cn-2；还有sk-cn-token-12345🐾";
    let out = sanitize_plain(adjacent, "", 200);
    for bad in ["tok-cn-1", "kv-cn-2", "sk-cn-token-12345"] {
        assert!(!out.contains(bad), "leaked {bad} in {out}");
    }
    assert!(out.contains("请看") && out.contains("🐾"), "{out}");

    // 短/截断键值与长 token 混合文本不 panic，也不泄露长 token。
    let mixed = "api_key=  token: bearer sk-short 词 sk-longsecret999999999999 结尾";
    let out_mixed = sanitize_plain(mixed, "", 200);
    assert!(!out_mixed.contains("longsecret"), "{out_mixed}");
    assert!(out_mixed.contains("结尾"), "{out_mixed}");
    assert_eq!(sanitize_plain("sk-short", "", 64), "sk-short");
    for cap in 0..mixed.chars().count() {
        let _ = sanitize_plain(mixed, "longsecret", cap);
    }
}
