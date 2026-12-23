//! 错误正文先脱敏后截断与 URL 凭据脱敏的纯函数单元测试（不依赖回环网络）。

use std::{io::BufReader, time::Duration};

use super::{Client, LlmError, extract_error_redacted};

fn client() -> Client {
    Client::build(Duration::from_secs(1), Duration::from_secs(2), None)
}

#[test]
fn extract_error_redacts_key_and_userinfo_before_truncating_at_200_chars() {
    let key = "sk-boundary-secret-token-987654321";
    // 让 key 恰好横跨第 200 个字符，且总长度超过 600 字节。
    let pad_before = "a".repeat(190);
    let pad_after = "z".repeat(500);
    let body = format!("{pad_before}{key}{pad_after}");
    assert!(body.len() > 600);
    let out = extract_error_redacted(&body, key);
    assert!(out.contains("<key>"), "{out}");
    for prefix in ["sk-bound", "boundary", "secret-token"] {
        assert!(!out.contains(prefix), "leaked {prefix} in {out}");
    }
    assert!(out.ends_with('…'), "{out}");

    // URL userinfo 横跨第 200 个字符时同样在截断前打码。
    let (scheme, host) = ("https", "api.example.invalid/v1");
    let url = format!("{scheme}://alice:hunter2pw@{host}");
    // 182 + 8("https://") = 190，userinfo 占 190..205 横跨第 200 字符；打码后 <redacted> 占 190..200 完整可见。
    let body_url = format!("{}{url}{pad_after}", "b".repeat(182));
    let out_url = extract_error_redacted(&body_url, "");
    assert!(
        !out_url.contains("alice") && !out_url.contains("hunter2"),
        "{out_url}"
    );
    assert!(
        out_url.contains("<redacted>") && out_url.ends_with('…'),
        "{out_url}"
    );
}

#[test]
fn stream_error_paths_redact_key_before_truncation() {
    let c = client();
    let key = "sk-stream-boundary-secret-123456";
    let pad_after = "x".repeat(500);

    // OpenAI 非 SSE 纯文本错误（> 600B）。
    let oai_raw = format!("{}{key}{pad_after}", "p".repeat(190));
    let err = c
        .read_stream_with_key(BufReader::new(oai_raw.as_bytes()), key, &mut |_| true)
        .unwrap_err()
        .to_string();
    assert!(
        !err.contains("sk-stream") && !err.contains("boundary"),
        "{err}"
    );

    // OpenAI 非 SSE 无有效内容 JSON（> 600B）。
    let oai_json = format!("{{\"note\":\"{}{key}{pad_after}\"}}", "q".repeat(180));
    let err = c
        .read_stream_with_key(BufReader::new(oai_json.as_bytes()), key, &mut |_| true)
        .unwrap_err()
        .to_string();
    assert!(
        !err.contains("sk-stream") && !err.contains("boundary"),
        "{err}"
    );

    // Anthropic SSE error 事件（> 600B）。
    let anth_sse = format!(
        "data: {{\"type\":\"error\",\"error\":{{\"message\":\"{}{key}{pad_after}\"}}}}\n\n",
        "r".repeat(160)
    );
    let err = c
        .read_anthropic_stream_with_key(BufReader::new(anth_sse.as_bytes()), key, &mut |_| true)
        .unwrap_err()
        .to_string();
    assert!(
        !err.contains("sk-stream") && !err.contains("boundary"),
        "{err}"
    );

    // Anthropic 非 SSE 错误 JSON 与非 JSON 文本（> 600B）。
    let anth_json = format!(
        "{{\"type\":\"error\",\"error\":{{\"message\":\"{}{key}{pad_after}\"}}}}",
        "s".repeat(160)
    );
    let err = c
        .read_anthropic_stream_with_key(BufReader::new(anth_json.as_bytes()), key, &mut |_| true)
        .unwrap_err()
        .to_string();
    assert!(
        !err.contains("sk-stream") && !err.contains("boundary"),
        "{err}"
    );

    let anth_raw = format!("{}{key}{pad_after}", "t".repeat(190));
    let err = c
        .read_anthropic_stream_with_key(BufReader::new(anth_raw.as_bytes()), key, &mut |_| true)
        .unwrap_err()
        .to_string();
    assert!(
        !err.contains("sk-stream") && !err.contains("boundary"),
        "{err}"
    );
}

#[test]
fn llm_error_redacted_masks_userinfo_even_with_short_key() {
    let (scheme, host) = ("https", "api.example.invalid/v1");
    let msg = format!("connect failed: {scheme}://u1:secretpw@{host}");
    for err in [
        LlmError::Transport(msg.clone()),
        LlmError::Status(500, msg.clone()),
        LlmError::Invalid(msg.clone()),
        LlmError::Stream(msg),
    ] {
        let out = err.redacted("k").to_string();
        assert!(!out.contains("u1") && !out.contains("secretpw"), "{out}");
        assert!(out.contains("<redacted>"), "{out}");
    }
}

#[test]
fn read_line_handles_non_utf8_and_multibyte_budget_boundary() {
    use super::stream_io::read_line;

    // 非法 UTF-8 字节有损替换，不误报为传输错误。
    let mut reader = BufReader::new(&b"data: \xff\xfeok\n"[..]);
    let mut line = String::new();
    let mut budget = 1024;
    let n = read_line(&mut reader, &mut line, &mut budget).unwrap();
    assert_eq!(n, 11);
    assert!(line.starts_with("data: ") && line.ends_with("ok"), "{line}");

    // 多字节 UTF-8 字符跨过流总预算上限时，准确报 Stream 超限而非 Transport UTF-8 错。
    let chinese = "喵".repeat(10); // 30 bytes
    let mut reader = BufReader::new(chinese.as_bytes());
    let mut budget = 4; // allowed = 5，会落在第二个 '喵'（字节 3..6）中间
    let err = read_line(&mut reader, &mut line, &mut budget).unwrap_err();
    assert!(matches!(err, LlmError::Stream(_)), "unexpected: {err:?}");
}

#[test]
fn extract_error_parses_long_json_before_truncating() {
    let padding = "x".repeat(700);
    let body =
        format!("{{\"meta\":\"{padding}\",\"error\":{{\"message\":\"配额已用尽，请稍后再试\"}}}}");
    assert!(body.len() > 600);
    assert_eq!(extract_error_redacted(&body, ""), "配额已用尽，请稍后再试");
}

#[test]
fn anthropic_eof_flushes_named_tool_event_and_skips_empty_name() {
    use super::StreamEvent;

    let c = client();
    let sse = concat!(
        "data: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"tool_use\",\"id\":\"t1\",\"name\":\"\"}}\n\n",
        "data: {\"type\":\"content_block_start\",\"index\":1,\"content_block\":{\"type\":\"tool_use\",\"id\":\"t2\",\"name\":\"get_time\"}}\n\n",
        "data: {\"type\":\"content_block_delta\",\"index\":1,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"{\\\"tz\\\":\\\"UTC\\\"}\"}}\n\n",
    );
    let mut emitted_tools = Vec::new();
    let out = c
        .read_anthropic_stream(BufReader::new(sse.as_bytes()), &mut |ev| {
            if let StreamEvent::Tool(call) = ev {
                emitted_tools.push(call);
            }
            true
        })
        .unwrap();
    assert_eq!(out.tool_calls.len(), 1);
    assert_eq!(out.tool_calls[0].function.name, "get_time");
    assert_eq!(emitted_tools.len(), 1);
    assert_eq!(emitted_tools[0].id, "t2");
}
