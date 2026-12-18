//! HTTP 客户端本机回环假服务、超时截断与密钥脱敏测试。
//! 子模块导航：可选真机联网与 Anthropic 端点回环测试 live_and_anthropic。

mod live_and_anthropic;

use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    thread,
    time::Instant,
};

use super::super::*;

pub(super) fn client() -> Client {
    Client::new(Duration::from_secs(5)).unwrap()
}

// 下面几项连的是本机回环上的一个假服务：不碰外网，也不走环境变量里的代理。

/// 起一个只接一次连接的假服务：读完请求，按 `script` 回话，回完关连接。返回它的基址。
pub(super) fn serve(script: impl FnOnce(&mut TcpStream, &[u8]) + Send + 'static) -> String {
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
pub(super) fn start_stream(stream: &mut TcpStream) {
    let _ = stream.write_all(
        b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n",
    );
}

const MEOW: &str =
    "data: {\"choices\":[{\"delta\":{\"content\":\"喵\"},\"finish_reason\":null}]}\n\n";

/// 连本机的客户端：不走代理，读超时与整条流的上限都给短的。
pub(super) fn local(read_timeout: Duration, stream_time: Duration) -> Client {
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
