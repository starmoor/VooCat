//! HTTP 客户端纯内存流读取、非 SSE 兜底与 Anthropic 响应解析单元测试。

use std::io::{self, BufReader, Read};

use super::super::*;

fn client() -> Client {
    Client::new(Duration::from_secs(5)).unwrap()
}

#[test]
fn reads_a_fake_stream() {
    let stream = concat!(
        "data: {\"choices\":[{\"delta\":{\"content\":\"喵\"},\"finish_reason\":null}]}\n",
        "data: {\"choices\":[{\"delta\":{\"content\":\"呜\"},\"finish_reason\":null}]}\n",
        "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}],\"usage\":{\"total_tokens\":9}}\n",
        "data: [DONE]\n",
    );
    let mut events = Vec::new();
    let outcome = client()
        .read_stream(BufReader::new(stream.as_bytes()), &mut |e| {
            events.push(e);
            true
        })
        .unwrap();
    assert_eq!(outcome.content, "喵呜");
    assert_eq!(outcome.finish_reason, "stop");
    assert_eq!(outcome.usage, Some(json!({"total_tokens": 9})));
    assert_eq!(events.len(), 2);
}

#[test]
fn callback_can_cancel() {
    let stream = concat!(
        "data: {\"choices\":[{\"delta\":{\"content\":\"一\"},\"finish_reason\":null}]}\n",
        "data: {\"choices\":[{\"delta\":{\"content\":\"二\"},\"finish_reason\":null}]}\n",
    );
    let outcome = client()
        .read_stream(BufReader::new(stream.as_bytes()), &mut |_| false)
        .unwrap();
    assert_eq!(outcome.content, "一");
}

#[test]
fn error_body_is_humanized() {
    assert_eq!(
        extract_error("{\"error\":{\"message\":\"key 无效\"}}"),
        "key 无效"
    );
    assert_eq!(extract_error("{\"msg\":\"余额不足\"}"), "余额不足");
    assert_eq!(extract_error("plain text"), "plain text");
}

#[test]
fn long_error_body_truncates_on_a_char_boundary() {
    // 超过 600 字节的正文按前 200 个字截断。每个字 3 字节时切点必须落在字边上，不能 panic，
    // 也不能切出半个字。
    let body = "余额不足".repeat(100);
    let text = extract_error(&body);
    assert!(text.ends_with('…'));
    let kept = text.trim_end_matches('…').chars().count();
    assert_eq!(kept, 200);
    // 不到 200 个字但超过 600 字节的，比如全是 4 字节的表情，也不能 panic。
    let emoji = "\u{1F600}".repeat(160);
    assert_eq!(extract_error(&emoji), format!("{emoji}…"));
}

#[test]
fn error_inside_the_stream_fails_the_chat() {
    let stream = concat!(
        "data: {\"choices\":[{\"delta\":{\"content\":\"你\"},\"finish_reason\":null}]}\n",
        "data: {\"error\":{\"code\":\"1301\",\"message\":\"内容不安全\"}}\n",
    );
    let err = client()
        .read_stream(BufReader::new(stream.as_bytes()), &mut |_| true)
        .unwrap_err();
    assert_eq!(err, LlmError::Stream("内容不安全".into()));
}

#[test]
fn ping_needs_at_least_one_piece() {
    let empty = ChatOutcome::default();
    assert!(matches!(
        ping_ok(empty, "m"),
        Err(LlmError::Stream(message)) if message.contains("模型 m")
    ));
    // 思考模型先吐推理、回调就喊停时正文是空的，照样算通。
    let reasoning = ChatOutcome {
        reasoning: "想".into(),
        ..ChatOutcome::default()
    };
    assert_eq!(ping_ok(reasoning, "m").unwrap().reasoning, "想");
}

#[test]
fn read_bounded_cuts_and_keeps_the_rest_readable() {
    let mut reader = io::Cursor::new(vec![b'a'; 100]);
    assert_eq!(read_bounded(&mut reader, 10).unwrap(), "a".repeat(10));
    // 上限之内原样读完。
    let mut reader = io::Cursor::new(b"abc".to_vec());
    assert_eq!(read_bounded(&mut reader, 10).unwrap(), "abc");
    // 坏字节换成替换符，不因为一个坏字节整段丢掉。
    let mut reader = io::Cursor::new(vec![b'a', 0xFF, b'b']);
    assert_eq!(read_bounded(&mut reader, 10).unwrap(), "a\u{FFFD}b");
    // 读到一半出错，原因交出去，不当成空正文。
    struct Broken;
    impl Read for Broken {
        fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
            Err(io::Error::other("断流"))
        }
    }
    assert_eq!(
        read_bounded(&mut Broken, 10).unwrap_err().to_string(),
        "断流"
    );
}

#[test]
fn invalid_host_is_invalid() {
    let mut provider = Provider::deepseek("k");
    provider.base_url = "no-scheme".into();
    let err = client().ping(&provider).unwrap_err();
    assert!(
        matches!(err, LlmError::Transport(_) | LlmError::Invalid(_)),
        "{err:?}"
    );
}

#[test]
fn crlf_line_endings_and_a_done_marker_are_handled() {
    let stream = concat!(
        "data: {\"choices\":[{\"delta\":{\"content\":\"喵\"},\"finish_reason\":null}]}\r\n",
        "\r\n",
        "data: [DONE]\r\n",
    );
    let outcome = client()
        .read_stream(BufReader::new(stream.as_bytes()), &mut |_| true)
        .unwrap();
    assert_eq!(outcome.content, "喵");
}

#[test]
fn a_line_and_a_stream_have_caps_on_fake_streams() {
    // 对端不换行一直发：读满一行上限就报错，内存不跟着涨。
    let endless = format!("data: {}", "a".repeat(MAX_LINE_BYTES as usize + 10));
    let err = client()
        .read_stream(BufReader::new(endless.as_bytes()), &mut |_| true)
        .unwrap_err();
    assert!(
        matches!(err, LlmError::Stream(ref m) if m.contains("一行")),
        "{err}"
    );
    // 行都规矩，但一条流永远发不完：读满总上限就报错。
    let noise = ": keep-alive\n".repeat((MAX_STREAM_BYTES / 13 + 2) as usize);
    let err = client()
        .read_stream(BufReader::new(noise.as_bytes()), &mut |_| true)
        .unwrap_err();
    assert!(
        matches!(err, LlmError::Stream(ref m) if m.contains("这条流")),
        "{err}"
    );
}

#[test]
fn non_sse_json_completion_and_errors_are_handled_instead_of_silent_empty() {
    // 兼容网关忽略 stream:true、直接以 HTTP 200 返回非流式 JSON 正文。
    let json_reply = r#"{"choices":[{"index":0,"message":{"role":"assistant","content":"喵，我在呢！"},"finish_reason":"stop"}],"usage":{"total_tokens":12}}"#;
    let mut events = Vec::new();
    let outcome = client()
        .read_stream(BufReader::new(json_reply.as_bytes()), &mut |e| {
            events.push(e);
            true
        })
        .unwrap();
    assert_eq!(outcome.content, "喵，我在呢！");
    assert_eq!(outcome.finish_reason, "stop");
    assert_eq!(outcome.usage, Some(json!({"total_tokens": 12})));
    assert_eq!(events, vec![StreamEvent::Text("喵，我在呢！".into())]);

    // HTTP 200 包裹业务错误 JSON（无 data: 前缀）不得静默返回空正文。
    let json_err = r#"{"error":{"code":"1301","message":"模型配额已用尽"}}"#;
    let err = client()
        .read_stream(BufReader::new(json_err.as_bytes()), &mut |_| true)
        .unwrap_err();
    assert_eq!(err, LlmError::Stream("模型配额已用尽".into()));

    // 顶层 code/msg 业务错误同样返回错误。
    let glm_err = r#"{"code":10001,"msg":"模型不可用"}"#;
    let err = client()
        .read_stream(BufReader::new(glm_err.as_bytes()), &mut |_| true)
        .unwrap_err();
    assert_eq!(err, LlmError::Stream("模型不可用".into()));

    // 完全空的 HTTP 200 响应体返回明确错误。
    let err = client()
        .read_stream(BufReader::new(&b""[..]), &mut |_| true)
        .unwrap_err();
    assert!(matches!(err, LlmError::Stream(ref m) if m.contains("空响应")));

    // HTTP 200 非 JSON 页面（如代理 HTML）返回错误而非空回复。
    let err = client()
        .read_stream(
            BufReader::new(b"<html>502 Bad Gateway</html>".as_slice()),
            &mut |_| true,
        )
        .unwrap_err();
    assert!(matches!(err, LlmError::Stream(ref m) if m.contains("不是 SSE")));
}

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
