//! 实例控制管道：`\\.\pipe\voocat-<id>`，一行请求换一行回复，都以 `\n` 结尾。
//! 成帧逻辑共用 `whisker_platform::framing`，这里只管 Windows 命名管道的重叠 IO 与超时。
//! 等连接、读请求、写回复全部带整段超时并与客户端错开，客户端连上不发话或不读回复都不会把整条通道卡死。
//!
//! 子模块导航：重叠 IO 事件与带整段超时双工流 `stream`。

use std::{
    io,
    time::{Duration, Instant},
};

use whisker_platform::framing::{
    CLIENT_TIMEOUT, MAX_LINE, SERVER_CONNECT_TIMEOUT, SERVER_READ_TIMEOUT, SERVER_WRITE_TIMEOUT,
    read_line, serve_once, write_line,
};
use windows::Win32::Foundation::{
    CloseHandle, ERROR_PIPE_CONNECTED, GENERIC_READ, GENERIC_WRITE, HANDLE,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, FILE_SHARE_MODE,
    OPEN_EXISTING, PIPE_ACCESS_DUPLEX,
};
use windows::Win32::System::IO::OVERLAPPED;
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE, PIPE_TYPE_BYTE,
    PIPE_WAIT,
};
use windows::core::{HRESULT, PCWSTR};

use crate::{to_io, to_wide};

mod stream;
use stream::{HRESULT_IO_PENDING, IoEvent, PipeStream, wait_overlapped};

const HRESULT_PIPE_CONNECTED: HRESULT =
    HRESULT(0x8007_0000u32 as i32 | ERROR_PIPE_CONNECTED.0 as i32);
/// 写完回复后最多等客户端这么久读走并关闭，避免 `DisconnectNamedPipe` 过早截断响应又不会被卡死。
const SERVER_DRAIN_TIMEOUT: Duration = Duration::from_millis(200);

pub fn pipe_name(id: &str) -> String {
    format!(r"\\.\pipe\voocat-{id}")
}

/// 控制通道的服务端。`create` 占住名字，`serve` 开始接客。
pub struct PipeServer {
    /// 句柄按整数存，原生句柄类型不能跨线程移动，而服务要挪到管道线程上跑。
    raw: isize,
}

impl Drop for PipeServer {
    fn drop(&mut self) {
        // SAFETY: handle 由 create 得到并独占持有。
        unsafe {
            let _ = CloseHandle(HANDLE(self.raw as *mut core::ffi::c_void));
        }
    }
}

impl PipeServer {
    /// 建出第一个实例。管道已存在时失败，说明同 id 的实例已经在跑。
    pub fn create(id: &str) -> io::Result<PipeServer> {
        let name = to_wide(&pipe_name(id));
        // SAFETY: name 在本函数期间活着；其余参数都是立即数。
        // 只放行本用户、SYSTEM 与管理员；查不到自己的 SID 时退回仅创建者/管理员 SDDL（构造失败则报错）。
        let security = crate::security::PipeSecurity::for_current_user_or_owner()?;
        let handle = unsafe {
            CreateNamedPipeW(
                PCWSTR(name.as_ptr()),
                PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE | FILE_FLAG_OVERLAPPED,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
                1,
                4096,
                4096,
                0,
                security
                    .attributes()
                    .as_ref()
                    .map(|a| a as *const windows::Win32::Security::SECURITY_ATTRIBUTES),
            )
        };
        if handle.is_invalid() {
            return Err(io::Error::last_os_error());
        }
        Ok(PipeServer {
            raw: handle.0 as isize,
        })
    }
}

/// 等一个客户端连上管道，单次最多等 `SERVER_CONNECT_TIMEOUT`，超时返回 `Ok(false)` 便于循环重入。
fn accept_once(pipe: HANDLE, event: &IoEvent) -> io::Result<bool> {
    event.reset()?;
    let mut ov = OVERLAPPED {
        hEvent: event.0,
        ..Default::default()
    };
    // SAFETY: ov.hEvent 有效，且等待完成后才离开作用域。
    match unsafe { ConnectNamedPipe(pipe, Some(&mut ov)) } {
        Ok(()) => Ok(true),
        Err(e) if e.code() == HRESULT_PIPE_CONNECTED => Ok(true),
        Err(e) if e.code() == HRESULT_IO_PENDING => {
            match wait_overlapped(pipe, &mut ov, SERVER_CONNECT_TIMEOUT) {
                Ok(_) => Ok(true),
                Err(err) if err.kind() == io::ErrorKind::TimedOut => Ok(false),
                Err(err) => Err(err),
            }
        }
        Err(e) => Err(to_io(e)),
    }
}

impl whisker_platform::platform::ControlListener for PipeServer {
    /// 循环接客，每条请求交给 handler。等连接、读请求与写回复都有整段超时，单条异常客户端不会卡死整条通道。
    fn serve(
        self: Box<Self>,
        handler: whisker_platform::platform::ControlHandler,
    ) -> io::Result<()> {
        let pipe = HANDLE(self.raw as *mut core::ffi::c_void);
        let connect_event = IoEvent::new()?;
        let handler = &*handler;
        loop {
            if !accept_once(pipe, &connect_event)? {
                continue;
            }
            if let Ok(mut stream) =
                PipeStream::new(pipe, SERVER_READ_TIMEOUT, SERVER_WRITE_TIMEOUT, None)
                && matches!(serve_once(&mut stream, handler), Ok(true))
            {
                stream.wait_client_close(SERVER_DRAIN_TIMEOUT);
            }
            // SAFETY: pipe 是有效的管道句柄。
            unsafe {
                let _ = DisconnectNamedPipe(pipe);
            }
        }
    }
}

/// 当客户端：连上去问一句，等回复。整轮受 `CLIENT_TIMEOUT` 约束，与服务端超时错开。
pub fn request(id: &str, line: &str) -> io::Result<String> {
    let name = to_wide(&pipe_name(id));
    // SAFETY: name 在本函数期间活着。
    let pipe = unsafe {
        CreateFileW(
            PCWSTR(name.as_ptr()),
            (GENERIC_READ | GENERIC_WRITE).0,
            FILE_SHARE_MODE(0),
            None,
            OPEN_EXISTING,
            FILE_FLAG_OVERLAPPED,
            None,
        )
        .map_err(to_io)?
    };
    let deadline = Instant::now() + CLIENT_TIMEOUT;
    let reply = PipeStream::new(pipe, CLIENT_TIMEOUT, CLIENT_TIMEOUT, Some(deadline)).and_then(
        |mut stream| {
            write_line(&mut stream, line, MAX_LINE)?;
            read_line(&mut stream, MAX_LINE)?
                .ok_or_else(|| io::Error::new(io::ErrorKind::UnexpectedEof, "控制通道提前断开"))
        },
    );
    // SAFETY: pipe 是有效的文件句柄。
    unsafe {
        let _ = CloseHandle(pipe);
    }
    reply
}
