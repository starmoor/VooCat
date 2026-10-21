//! HTTP 客户端的测试：一段段假流，加上本机回环上的假服务。都不碰外网。

use super::*;
use std::{
    io::Write,
    net::{TcpListener, TcpStream},
    thread,
    time::Instant,
};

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

// 下面几项连的是本机回环上的一个假服务：不碰外网，也不走环境变量里的代理。

/// 起一个只接一次连接的假服务：读完请求，按 `script` 回话，回完关连接。返回它的基址。
fn serve(script: impl FnOnce(&mut TcpStream, &[u8]) + Send + 'static) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let request = drain_request(&mut stream);
        script(&mut stream, &request);
    });
    base
}

/// 把请求整个读完。对端还没发完就回话或关连接，它那边看到的是连接被重置，报出来的就不是想测的错误。
fn drain_request(stream: &mut TcpStream) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut buf = [0u8; 4096];
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(head_end) = bytes.windows(4).position(|w| w == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&bytes[..head_end]).to_ascii_lowercase();
            let length = head
                .lines()
                .find_map(|l| l.strip_prefix("content-length:"))
                .and_then(|v| v.trim().parse::<usize>().ok())
                .unwrap_or(0);
            if bytes.len() >= head_end + 4 + length {
                break;
            }
        }
        if Instant::now() > deadline {
            break;
        }
        let Ok(read) = stream.read(&mut buf) else {
            break;
        };
        if read == 0 {
            break;
        }
        bytes.extend_from_slice(&buf[..read]);
    }
    bytes
}

/// 回一段流式响应的头：不报长度，关连接才算完，与真实服务商的 SSE 一样。
fn start_stream(stream: &mut TcpStream) {
    let _ = stream.write_all(
        b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n",
    );
}

const MEOW: &str =
    "data: {\"choices\":[{\"delta\":{\"content\":\"喵\"},\"finish_reason\":null}]}\n\n";

/// 连本机的客户端：不走代理，读超时与整条流的上限都给短的。
fn local(read_timeout: Duration, stream_time: Duration) -> Client {
    Client::build(read_timeout, stream_time, None)
}

fn local_provider(base: &str, key: &str) -> Provider {
    let mut provider = Provider::deepseek(key);
    provider.base_url = base.to_string();
    provider
}

#[test]
fn a_server_that_never_answers_times_out_on_the_first_byte() {
    let base = serve(|_stream, _request| thread::sleep(Duration::from_secs(2)));
    let client = local(Duration::from_millis(300), Duration::from_secs(10));
    let started = Instant::now();
    let err = client.ping(&local_provider(&base, "k")).unwrap_err();
    assert!(matches!(err, LlmError::Transport(_)), "{err:?}");
    assert!(err.to_string().to_lowercase().contains("timeout"), "{err}");
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "等了 {:?}",
        started.elapsed()
    );
}

#[test]
fn a_stream_that_stalls_halfway_times_out() {
    let base = serve(|stream, _request| {
        start_stream(stream);
        let _ = stream.write_all(MEOW.as_bytes());
        // 说了一半就不吭声了，也不关连接。
        thread::sleep(Duration::from_secs(2));
    });
    let client = local(Duration::from_millis(300), Duration::from_secs(10));
    let started = Instant::now();
    let err = client
        .chat(
            &local_provider(&base, "k"),
            &[Message::user("在吗")],
            &[],
            |_| true,
        )
        .unwrap_err();
    assert!(matches!(err, LlmError::Transport(_)), "{err:?}");
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "等了 {:?}",
        started.elapsed()
    );
}

#[test]
fn done_marker_ends_the_read_without_waiting_for_the_server_to_close() {
    let base = serve(|stream, _request| {
        start_stream(stream);
        let _ = stream.write_all(MEOW.as_bytes());
        let _ = stream.write_all(b"data: [DONE]\n\n");
        // 说完了却迟迟不关连接。
        thread::sleep(Duration::from_secs(2));
    });
    let client = local(Duration::from_millis(300), Duration::from_secs(10));
    let started = Instant::now();
    let outcome = client
        .chat(
            &local_provider(&base, "k"),
            &[Message::user("在吗")],
            &[],
            |_| true,
        )
        .unwrap();
    assert_eq!(outcome.content, "喵");
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "读到 [DONE] 就该停，却等了 {:?}",
        started.elapsed()
    );
}

#[test]
fn a_stream_that_never_ends_is_cut_off_by_the_total_limit() {
    let base = serve(|stream, _request| {
        start_stream(stream);
        // 每隔一小会儿滴一行：每次读都等得到，单次读的超时永远不会触发。
        while stream.write_all(b": keep-alive\n\n").is_ok() {
            thread::sleep(Duration::from_millis(50));
        }
    });
    let client = local(Duration::from_secs(2), Duration::from_millis(600));
    let started = Instant::now();
    let err = client
        .chat(
            &local_provider(&base, "k"),
            &[Message::user("在吗")],
            &[],
            |_| true,
        )
        .unwrap_err();
    assert!(
        matches!(err, LlmError::Transport(ref m) if m.to_lowercase().contains("timeout")),
        "{err:?}"
    );
    assert!(
        started.elapsed() < Duration::from_secs(3),
        "整条流的上限没兜住：{:?}",
        started.elapsed()
    );
}

#[test]
fn a_half_line_at_the_end_is_ignored_and_the_rest_kept() {
    // 对端发到最后断线，留下半行。半行不是 JSON，丢掉，前面收到的照常交出去。
    let base = serve(|stream, _request| {
        start_stream(stream);
        let _ = stream.write_all(MEOW.as_bytes());
        let _ = stream.write_all(b"data: {\"choices\":[{\"delta\":{\"con");
    });
    let client = local(Duration::from_secs(5), Duration::from_secs(30));
    let outcome = client
        .chat(
            &local_provider(&base, "k"),
            &[Message::user("在吗")],
            &[],
            |_| true,
        )
        .unwrap();
    assert_eq!(outcome.content, "喵");
}

#[test]
fn an_error_body_never_carries_the_key() {
    // 有的服务会把收到的 key 原样回显在错误正文里，而这些正文要进日志与终端。
    let key = "sk-secret-0123456789";
    let base = serve(|stream, request| {
        let echoed = String::from_utf8_lossy(request)
            .lines()
            .find(|l| l.to_ascii_lowercase().starts_with("authorization:"))
            .unwrap_or_default()
            .to_string();
        let body = format!("{{\"error\":{{\"message\":\"Incorrect API key: {echoed}\"}}}}");
        let head = format!(
            "HTTP/1.1 401 Unauthorized\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        );
        let _ = stream.write_all(head.as_bytes());
        let _ = stream.write_all(body.as_bytes());
    });
    let client = local(Duration::from_secs(5), Duration::from_secs(30));
    let err = client.ping(&local_provider(&base, key)).unwrap_err();
    assert!(matches!(err, LlmError::Status(401, _)), "{err:?}");
    let text = err.to_string();
    assert!(!text.contains(key), "{text}");
    assert!(text.contains("<key>"), "{text}");
}

#[test]
fn a_huge_error_body_is_not_read_to_the_end() {
    // 非 2xx 的正文只读前 64 KiB。服务端没完没了地回错误页时，不设上限就要读到整条流的总时长才停。
    let base = serve(|stream, _request| {
        let _ = stream.write_all(
            b"HTTP/1.1 500 Internal Server Error\r\nContent-Type: text/plain\r\nConnection: close\r\n\r\n",
        );
        // 一直写到对端断开。
        while stream.write_all(&[b'x'; 16 * 1024]).is_ok() {}
    });
    let client = local(Duration::from_secs(5), Duration::from_secs(30));
    let started = Instant::now();
    let err = client.ping(&local_provider(&base, "k")).unwrap_err();
    let LlmError::Status(code, body) = err else {
        panic!("该是 500：{err:?}");
    };
    assert_eq!(code, 500);
    assert!(body.chars().count() <= 201, "{body}");
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "错误正文没限长，读了 {:?}",
        started.elapsed()
    );
}

/// 真连一次 DeepSeek。需要环境变量 DEEPSEEK_API_KEY，默认不跑。
#[test]
#[ignore]
fn live_deepseek_tool_call() {
    let key = std::env::var("DEEPSEEK_API_KEY").expect("DEEPSEEK_API_KEY");
    let mut provider = Provider::deepseek(key);
    if let Ok(model) = std::env::var("DEEPSEEK_MODEL") {
        provider.model = model;
    }
    let tools = [ToolDef::function(
        "drink_water",
        "提醒主人喝水",
        json!({"type":"object","properties":{"sips":{"type":"integer","description":"喝几口"}},"required":["sips"]}),
    )];
    let mut events = Vec::new();
    let outcome = client()
        .chat(
            &provider,
            &[
                Message::system("你是一只猫。需要主人做事时调用工具。"),
                Message::user("我该喝水了吗？"),
            ],
            &tools,
            |e| {
                events.push(e);
                true
            },
        )
        .unwrap();
    eprintln!(
        "deepseek finish={} content={:?} reasoning={} chars tools={:?}",
        outcome.finish_reason,
        outcome.content,
        outcome.reasoning.chars().count(),
        outcome.tool_calls
    );
    assert!(!outcome.tool_calls.is_empty() || !outcome.content.is_empty());
}

/// 真连一次 GLM。需要环境变量 ZHIPU_API_KEY，默认不跑。
#[test]
#[ignore]
fn live_glm_tool_call() {
    let key = std::env::var("ZHIPU_API_KEY").expect("ZHIPU_API_KEY");
    let mut provider = Provider::glm(key);
    if let Ok(model) = std::env::var("ZHIPU_MODEL") {
        provider.model = model;
    }
    let tools = [ToolDef::function(
        "drink_water",
        "提醒主人喝水",
        json!({"type":"object","properties":{"sips":{"type":"integer","description":"喝几口"}},"required":["sips"]}),
    )];
    let outcome = client().ping(&provider).unwrap();
    eprintln!("glm ping content={:?}", outcome.content);
    let outcome = client()
        .chat(
            &provider,
            &[
                Message::system("你是一只猫。需要主人做事时调用工具。"),
                Message::user("我该喝水了吗？"),
            ],
            &tools,
            |_| true,
        )
        .unwrap();
    eprintln!(
        "glm finish={} content={:?} tools={:?}",
        outcome.finish_reason, outcome.content, outcome.tool_calls
    );
    assert!(!outcome.tool_calls.is_empty() || !outcome.content.is_empty());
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
fn anthropic_endpoint_hits_v1_messages_with_headers() {
    let base = serve(|stream, req| {
        let text = String::from_utf8_lossy(req);
        assert!(
            text.starts_with("POST /api/anthropic/v1/messages "),
            "{text}"
        );
        let lower = text.to_ascii_lowercase();
        assert!(lower.contains("x-api-key: sk-anth-123"), "{text}");
        assert!(lower.contains("anthropic-version: 2023-06-01"), "{text}");
        assert!(!text.contains("tool_stream"), "{text}");
        start_stream(stream);
        let _ = stream.write_all(
            b"data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"\xE5\x96\xB5\"}}\n\ndata: {\"type\":\"message_stop\"}\n\n",
        );
    });
    let mut provider = Provider::glm("sk-anth-123");
    provider.base_url = format!("{base}/api/anthropic");
    let out = local(Duration::from_secs(5), Duration::from_secs(10))
        .chat(&provider, &[Message::user("在吗")], &[], |_| true)
        .unwrap();
    assert_eq!(out.content, "喵");
}
