//! Anthropic SSE/非 SSE 响应解析、用量合并与 OpenAI `stream_options` 回退单元测试。

use std::io::BufReader;

use super::{super::super::*, client};

#[test]
fn anthropic_body_and_sse_plus_non_sse_are_handled() {
    let mut provider = Provider::glm("k");
    provider.base_url = format!("{}/api/anthropic", "http://127.0.0.1:8000");
    let tools = [ToolDef::function("say", "说话", json!({"type":"object"}))];
    let body = build_anthropic_body(
        &provider,
        &[Message::system("你是猫"), Message::user("嗨")],
        &tools,
    );
    assert_eq!(body["system"], "你是猫");
    assert_eq!(body["max_tokens"], 1024);
    assert!(body.get("tool_stream").is_none());
    assert_eq!(body["tools"][0]["input_schema"]["type"], "object");

    let sse = concat!(
        "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"thinking_delta\",\"thinking\":\"想\"}}\n\n",
        "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":1,\"delta\":{\"type\":\"text_delta\",\"text\":\"喵\"}}\n\n",
        "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":2,\"content_block\":{\"type\":\"tool_use\",\"id\":\"tu_1\",\"name\":\"say\",\"input\":{}}}\n\n",
        "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":2,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"{\\\"a\\\":1}\"}}\n\n",
        "event: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":2}\n\n",
        "event: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"tool_use\"},\"usage\":{\"output_tokens\":7}}\n\n",
        "event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n",
    );
    let out = client()
        .read_anthropic_stream(BufReader::new(sse.as_bytes()), &mut |_| true)
        .unwrap();
    assert_eq!(out.reasoning, "想");
    assert_eq!(out.content, "喵");
    assert_eq!(out.finish_reason, "tool_use");
    assert_eq!(out.tool_calls.len(), 1);
    assert_eq!(out.tool_calls[0].function.arguments, "{\"a\":1}");

    let non_sse = r#"{"content":[{"type":"text","text":"在呢"}],"stop_reason":"end_turn"}"#;
    let out2 = client()
        .read_anthropic_stream(BufReader::new(non_sse.as_bytes()), &mut |_| true)
        .unwrap();
    assert_eq!(out2.content, "在呢");
    let err_sse = "data: {\"type\":\"error\",\"error\":{\"message\":\"模型不可用\"}}\n";
    assert_eq!(
        client()
            .read_anthropic_stream(BufReader::new(err_sse.as_bytes()), &mut |_| true)
            .unwrap_err(),
        LlmError::Stream("模型不可用".into())
    );
}

#[test]
fn openai_stream_options_injection_override_and_fallback() {
    let mut provider = Provider::deepseek("k");
    let body = build_openai_body(&provider, &[Message::user("hi")], &[]);
    assert_eq!(body["stream_options"], json!({"include_usage": true}));

    // Anthropic 端点绝不携带 stream_options。
    let mut anth = Provider::glm("k");
    anth.base_url.push_str("/api/anthropic");
    anth.extra
        .insert("stream_options".into(), json!({"include_usage": true}));
    let anth_body = build_anthropic_body(&anth, &[Message::user("hi")], &[]);
    assert!(anth_body.get("stream_options").is_none());

    // extra 显式设置 stream: false 时剥离自动注入的 stream_options。
    provider.extra.insert("stream".into(), json!(false));
    let non_stream = build_openai_body(&provider, &[Message::user("hi")], &[]);
    assert!(non_stream.get("stream_options").is_none());

    // extra 显式覆盖 stream_options 时以 extra 为准。
    provider.extra.insert("stream".into(), json!(true));
    provider
        .extra
        .insert("stream_options".into(), json!({"include_usage": false}));
    let overridden = build_openai_body(&provider, &[Message::user("hi")], &[]);
    assert_eq!(
        overridden["stream_options"],
        json!({"include_usage": false})
    );

    // 400/422 拒绝 stream_options 时仅重试一次；已吐出文本或非相关错误不重试。
    assert!(is_unsupported_stream_options_error(
        "Unknown parameter: 'stream_options'"
    ));
    assert!(should_retry_without_stream_options(
        &LlmError::Status(422, "include_usage is not supported".into()),
        false
    ));
    assert!(!should_retry_without_stream_options(
        &LlmError::Status(400, "invalid model".into()),
        false
    ));
    assert!(!should_retry_without_stream_options(
        &LlmError::Stream("stream_options unsupported".into()),
        true
    ));

    let mut attempts = Vec::new();
    let res = run_with_stream_options_fallback(
        |inc| {
            let b = if inc {
                json!({"stream": true, "stream_options": {"include_usage": true}})
            } else {
                json!({"stream": true})
            };
            (b, inc)
        },
        |body, _| {
            attempts.push(body.get("stream_options").is_some());
            if attempts.len() == 1 {
                Err(LlmError::Status(
                    400,
                    "unsupported field: stream_options".into(),
                ))
            } else {
                Ok(ChatOutcome {
                    content: "ok".into(),
                    ..ChatOutcome::default()
                })
            }
        },
        &mut |_| true,
    )
    .unwrap();
    assert_eq!(res.content, "ok");
    assert_eq!(attempts, vec![true, false]);

    // 即使重试也失败，最多只发两次请求。
    let mut tries = 0usize;
    let err = run_with_stream_options_fallback(
        |inc| (json!({"stream": true, "inc": inc}), inc),
        |_, _| {
            tries += 1;
            Err(LlmError::Status(400, "stream_options not allowed".into()))
        },
        &mut |_| true,
    )
    .unwrap_err();
    assert!(matches!(err, LlmError::Status(400, _)));
    assert_eq!(tries, 2);
}

#[test]
fn anthropic_stream_merges_message_start_and_delta_usage() {
    let sse = concat!(
        "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":180,\"cache_read_input_tokens\":120,\"cache_creation_input_tokens\":30,\"output_tokens\":1}}}\n\n",
        "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"喵\"}}\n\n",
        "event: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"input_tokens\":null,\"output_tokens\":25}}\n\n",
        "event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n",
    );
    let out = client()
        .read_anthropic_stream(BufReader::new(sse.as_bytes()), &mut |_| true)
        .unwrap();
    let usage = out.token_usage().unwrap();
    assert_eq!(usage.input_tokens, 180);
    assert_eq!(usage.output_tokens, 25);
    assert_eq!(usage.cache_read_tokens, 120);
    assert_eq!(usage.cache_write_tokens, 30);
}
