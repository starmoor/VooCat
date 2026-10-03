//! 控制通道成帧与超时约定：一行 JSON 请求换一行 JSON 回复，行尾是 `\n`。
//! 服务端与客户端共用这套成帧逻辑，在 Mac 上直接用双工 socket 覆盖半截请求、超长一行、CRLF、空输入与读超时。

use std::{
    io::{self, Read, Write},
    time::Duration,
};

/// 单行请求或回复的上限，超出立刻拒收，防止内存被撑爆。
pub const MAX_LINE: usize = 64 * 1024;
/// 服务端等待客户端连上的单次轮询超时，避免永远卡在 ConnectNamedPipe 上。
pub const SERVER_CONNECT_TIMEOUT: Duration = Duration::from_secs(1);
/// 服务端读请求、写回复的整段超时，与主循环处理上限（4 秒）和客户端超时错开。
pub const SERVER_READ_TIMEOUT: Duration = Duration::from_secs(3);
pub const SERVER_WRITE_TIMEOUT: Duration = Duration::from_secs(3);
/// 客户端等整轮请求与回复的超时，严格大于服务端读（3s）+ 主循环处理（4s）+ 服务端写（3s）。
pub const CLIENT_TIMEOUT: Duration = Duration::from_secs(12);

/// 读出一行以 `\n` 结尾的请求或回复。
/// - 对端一字节没发就关闭：返回 `Ok(None)`。
/// - 读到一半对端断了且没有 `\n`：返回 `UnexpectedEof`，不当作完整请求处理。
/// - 超过 `max_len`：返回 `InvalidData`。
/// - 自动去掉行尾 `\r`（兼容 CRLF）。
pub fn read_line<R: Read>(reader: &mut R, max_len: usize) -> io::Result<Option<String>> {
    let mut buf = Vec::new();
    let mut byte = [0u8; 1];
    loop {
        match reader.read(&mut byte) {
            Ok(0) => {
                if buf.is_empty() {
                    return Ok(None);
                }
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "控制通道请求不完整，缺少换行",
                ));
            }
            Ok(_) => {
                if byte[0] == b'\n' {
                    break;
                }
                if buf.len() >= max_len {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "控制通道的一行超过上限",
                    ));
                }
                buf.push(byte[0]);
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
    }
    if buf.last() == Some(&b'\r') {
        buf.pop();
    }
    Ok(Some(String::from_utf8_lossy(&buf).into_owned()))
}

/// 写出一行以 `\n` 结尾的消息并刷新。
/// 不允许正文里夹带 `\n` 或 `\r`，避免破坏行协议边界。
pub fn write_line<W: Write>(writer: &mut W, line: &str, max_len: usize) -> io::Result<()> {
    let bytes = line.as_bytes();
    if bytes.len() + 1 > max_len {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "控制通道的一行超过上限",
        ));
    }
    if bytes.contains(&b'\n') || bytes.contains(&b'\r') {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "控制通道的单行消息不能包含换行符",
        ));
    }
    writer.write_all(bytes)?;
    writer.write_all(b"\n")?;
    writer.flush()
}

/// 在一条已连接的双工流上服务一次单行请求。
/// 返回 `Ok(true)` 表示完成了一次完整应答；`Ok(false)` 表示对端空连接直接断开。
pub fn serve_once<S: Read + Write>(
    stream: &mut S,
    handler: &dyn Fn(&str) -> String,
) -> io::Result<bool> {
    let Some(line) = read_line(stream, MAX_LINE)? else {
        return Ok(false);
    };
    let reply = if line.trim().is_empty() {
        r#"{"ok":false,"error":"请求是空的"}"#.to_string()
    } else {
        handler(&line)
    };
    write_line(stream, &reply, MAX_LINE)?;
    Ok(true)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::net::UnixStream;
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    use std::thread;

    #[test]
    fn timeouts_are_staggered() {
        // 服务端读 + 主循环处理(4s) + 服务端写 < 客户端整轮超时，避免两侧同时撞车。
        let main_loop = Duration::from_secs(4);
        assert!(SERVER_READ_TIMEOUT < main_loop);
        assert!(SERVER_READ_TIMEOUT + main_loop + SERVER_WRITE_TIMEOUT < CLIENT_TIMEOUT);
    }

    #[test]
    fn duplex_socket_handles_fragmented_request_and_crlf() {
        let (mut server, mut client) = UnixStream::pair().unwrap();
        let handle = thread::spawn(move || {
            let served = serve_once(&mut server, &|req| {
                format!(r#"{{"ok":true,"echo":"{req}"}}"#)
            })
            .unwrap();
            assert!(served);
        });

        // 分两半发送，并用 CRLF 结尾。
        client.write_all(br#"{"cmd":"#).unwrap();
        client.flush().unwrap();
        thread::sleep(Duration::from_millis(15));
        client.write_all(b"\"status\"}\r\n").unwrap();
        client.flush().unwrap();

        let reply = read_line(&mut client, MAX_LINE).unwrap().unwrap();
        assert_eq!(reply, r#"{"ok":true,"echo":"{"cmd":"status"}"}"#);
        handle.join().unwrap();
    }

    #[test]
    fn duplex_socket_rejects_half_request_on_eof() {
        let (mut server, mut client) = UnixStream::pair().unwrap();
        let calls = Arc::new(AtomicUsize::new(0));
        let c = Arc::clone(&calls);
        let handle = thread::spawn(move || {
            serve_once(&mut server, &move |_| {
                c.fetch_add(1, Ordering::SeqCst);
                "{}".into()
            })
        });

        // 只发半截不给换行就关闭写端。
        client.write_all(br#"{"cmd":"status""#).unwrap();
        drop(client);

        let err = handle.join().unwrap().unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::UnexpectedEof);
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn duplex_socket_rejects_oversized_line() {
        let (mut server, mut client) = UnixStream::pair().unwrap();
        let handle = thread::spawn(move || read_line(&mut server, 64));

        client.write_all(&[b'a'; 80]).unwrap();
        client.write_all(b"\n").unwrap();
        let err = handle.join().unwrap().unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidData);
    }

    #[test]
    fn duplex_socket_handles_empty_eof_and_blank_line() {
        // 1. 连上直接断开，不调 handler。
        let (mut server, client) = UnixStream::pair().unwrap();
        let calls = Arc::new(AtomicUsize::new(0));
        let c = Arc::clone(&calls);
        drop(client);
        let served = serve_once(&mut server, &move |_| {
            c.fetch_add(1, Ordering::SeqCst);
            "{}".into()
        })
        .unwrap();
        assert!(!served);
        assert_eq!(calls.load(Ordering::SeqCst), 0);

        // 2. 发纯空白加 CRLF，直接回错，不调 handler。
        let (mut server, mut client) = UnixStream::pair().unwrap();
        let calls = Arc::new(AtomicUsize::new(0));
        let c = Arc::clone(&calls);
        let handle = thread::spawn(move || {
            serve_once(&mut server, &move |_| {
                c.fetch_add(1, Ordering::SeqCst);
                "{}".into()
            })
            .unwrap()
        });
        client.write_all(b"   \r\n").unwrap();
        let reply = read_line(&mut client, MAX_LINE).unwrap().unwrap();
        assert!(reply.contains("请求是空的"), "{reply}");
        assert!(handle.join().unwrap());
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn duplex_socket_times_out_silent_client() {
        let (mut server, _silent_client) = UnixStream::pair().unwrap();
        server
            .set_read_timeout(Some(Duration::from_millis(40)))
            .unwrap();
        let err = serve_once(&mut server, &|_| "{}".into()).unwrap_err();
        assert!(
            matches!(
                err.kind(),
                io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
            ),
            "应报超时错误，实际：{err:?}"
        );
    }
}
