//! 实例控制管道：`\\.\pipe\voocat-<id>`，一行请求换一行回复，都以 `\n` 结尾。
//! 成帧逻辑共用 `whisker_platform::framing`，这里只管 Windows 命名管道的重叠 IO 与超时。
//! 等连接、读请求、写回复全部带整段超时并与客户端错开，客户端连上不发话或不读回复都不会把整条通道卡死。

use std::{
    io::{self, Read, Write},
    time::{Duration, Instant},
};

use whisker_platform::framing::{
    CLIENT_TIMEOUT, MAX_LINE, SERVER_CONNECT_TIMEOUT, SERVER_READ_TIMEOUT, SERVER_WRITE_TIMEOUT,
    read_line, serve_once, write_line,
};
use windows::Win32::Foundation::{
    CloseHandle, ERROR_BROKEN_PIPE, ERROR_IO_PENDING, ERROR_PIPE_CONNECTED, GENERIC_READ,
    GENERIC_WRITE, HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, FILE_SHARE_MODE,
    OPEN_EXISTING, PIPE_ACCESS_DUPLEX, ReadFile, WriteFile,
};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE, PIPE_TYPE_BYTE,
    PIPE_WAIT,
};
use windows::Win32::System::Threading::{CreateEventW, ResetEvent, WaitForSingleObject};
use windows::core::{HRESULT, PCWSTR};

use crate::{to_io, to_wide};

const HRESULT_PIPE_CONNECTED: HRESULT =
    HRESULT(0x8007_0000u32 as i32 | ERROR_PIPE_CONNECTED.0 as i32);
const HRESULT_IO_PENDING: HRESULT = HRESULT(0x8007_0000u32 as i32 | ERROR_IO_PENDING.0 as i32);
const HRESULT_BROKEN_PIPE: HRESULT = HRESULT(0x8007_0000u32 as i32 | ERROR_BROKEN_PIPE.0 as i32);
/// 写完回复后最多等客户端这么久读走并关闭，避免 `DisconnectNamedPipe` 过早截断响应又不会被卡死。
const SERVER_DRAIN_TIMEOUT: Duration = Duration::from_millis(200);

pub fn pipe_name(id: &str) -> String {
    format!(r"\\.\pipe\voocat-{id}")
}

/// 手动重置事件句柄，供单次重叠 IO 等待超时用。
struct IoEvent(HANDLE);

impl IoEvent {
    fn new() -> io::Result<IoEvent> {
        // SAFETY: 创建匿名手动重置事件。
        let h = unsafe { CreateEventW(None, true, false, None) }.map_err(to_io)?;
        Ok(IoEvent(h))
    }

    fn reset(&self) -> io::Result<()> {
        // SAFETY: 句柄由本结构独占持有。
        unsafe { ResetEvent(self.0) }.map_err(to_io)
    }
}

impl Drop for IoEvent {
    fn drop(&mut self) {
        // SAFETY: 句柄由 IoEvent::new 创建并独占持有。
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

/// 等待一次挂起的重叠 IO；任何非完成路径都先取消并等待内核收回 IRP，避免释放栈上 `OVERLAPPED` 时发生 UB。
fn wait_overlapped(pipe: HANDLE, ov: &mut OVERLAPPED, timeout: Duration) -> io::Result<u32> {
    // 避开 Win32 `INFINITE`（u32::MAX）。
    let ms = timeout.as_millis().min((u32::MAX - 1) as u128) as u32;
    // SAFETY: ov.hEvent 是有效事件句柄，ov 在 GetOverlappedResult 返回前保持存活。
    let wait = unsafe { WaitForSingleObject(ov.hEvent, ms) };
    if wait == WAIT_OBJECT_0 {
        let mut transferred = 0u32;
        unsafe { GetOverlappedResult(pipe, ov, &mut transferred, false) }.map_err(to_io)?;
        return Ok(transferred);
    }
    let err = if wait == WAIT_TIMEOUT {
        io::Error::new(io::ErrorKind::TimedOut, "控制管道操作超时")
    } else {
        io::Error::last_os_error()
    };
    unsafe {
        let _ = CancelIoEx(pipe, Some(ov));
        let mut ignored = 0u32;
        let _ = GetOverlappedResult(pipe, ov, &mut ignored, true);
    }
    Err(err)
}

/// 带缓冲与整段超时的命名管道双工流，直接交给 `whisker_platform::framing` 做行成帧。
struct PipeStream {
    pipe: HANDLE,
    event: IoEvent,
    read_timeout: Duration,
    write_timeout: Duration,
    /// 客户端整轮截止时刻；为 None 时分别按首次读/首次写起算整段截止，防慢速逐字节攻击。
    deadline: Option<Instant>,
    read_deadline: Option<Instant>,
    write_deadline: Option<Instant>,
    buf: [u8; 2048],
    pos: usize,
    len: usize,
}

impl PipeStream {
    fn new(
        pipe: HANDLE,
        read_timeout: Duration,
        write_timeout: Duration,
        deadline: Option<Instant>,
    ) -> io::Result<PipeStream> {
        Ok(PipeStream {
            pipe,
            event: IoEvent::new()?,
            read_timeout,
            write_timeout,
            deadline,
            read_deadline: None,
            write_deadline: None,
            buf: [0u8; 2048],
            pos: 0,
            len: 0,
        })
    }

    fn remaining_phase(
        slot: &mut Option<Instant>,
        timeout: Duration,
        total: Option<Instant>,
        label: &str,
    ) -> io::Result<Duration> {
        let now = Instant::now();
        let phase = *slot.get_or_insert(now + timeout);
        let limit = total.map_or(phase, |t| phase.min(t));
        if now >= limit {
            return Err(io::Error::new(io::ErrorKind::TimedOut, label));
        }
        Ok(limit - now)
    }

    fn remaining_read(&mut self) -> io::Result<Duration> {
        Self::remaining_phase(
            &mut self.read_deadline,
            self.read_timeout,
            self.deadline,
            "控制管道读取超时",
        )
    }

    fn remaining_write(&mut self) -> io::Result<Duration> {
        Self::remaining_phase(
            &mut self.write_deadline,
            self.write_timeout,
            self.deadline,
            "控制管道写入超时",
        )
    }

    /// 写完回复后短时间等待客户端关闭管道，替代会永久阻塞的 `FlushFileBuffers`。
    fn wait_client_close(&mut self, timeout: Duration) {
        let Ok(()) = self.event.reset() else {
            return;
        };
        let mut ov = OVERLAPPED {
            hEvent: self.event.0,
            ..Default::default()
        };
        let mut scratch = [0u8; 1];
        // SAFETY: scratch 与 ov 在 wait_overlapped 完成前保持存活。
        if let Err(e) = unsafe { ReadFile(self.pipe, Some(&mut scratch), None, Some(&mut ov)) }
            && e.code() == HRESULT_IO_PENDING
        {
            let _ = wait_overlapped(self.pipe, &mut ov, timeout);
        }
    }
}

impl Read for PipeStream {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if out.is_empty() {
            return Ok(0);
        }
        if self.pos < self.len {
            let n = (self.len - self.pos).min(out.len());
            out[..n].copy_from_slice(&self.buf[self.pos..self.pos + n]);
            self.pos += n;
            return Ok(n);
        }
        let timeout = self.remaining_read()?;
        self.event.reset()?;
        let mut ov = OVERLAPPED {
            hEvent: self.event.0,
            ..Default::default()
        };
        // SAFETY: self.buf 与 ov 在 ReadFile / GetOverlappedResult 完成前一直活着。
        let res = unsafe { ReadFile(self.pipe, Some(&mut self.buf), None, Some(&mut ov)) };
        let got = match res {
            Ok(()) => {
                let mut transferred = 0u32;
                unsafe { GetOverlappedResult(self.pipe, &ov, &mut transferred, false) }
                    .map_err(to_io)?;
                transferred as usize
            }
            Err(e) if e.code() == HRESULT_IO_PENDING => {
                match wait_overlapped(self.pipe, &mut ov, timeout) {
                    Ok(n) => n as usize,
                    Err(err) if err.raw_os_error() == Some(ERROR_BROKEN_PIPE.0 as i32) => 0,
                    Err(err) => return Err(err),
                }
            }
            Err(e) if e.code() == HRESULT_BROKEN_PIPE => 0,
            Err(e) => return Err(to_io(e)),
        };
        self.pos = 0;
        self.len = got;
        if got == 0 {
            return Ok(0);
        }
        let n = got.min(out.len());
        out[..n].copy_from_slice(&self.buf[..n]);
        self.pos = n;
        Ok(n)
    }
}

impl Write for PipeStream {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        if data.is_empty() {
            return Ok(0);
        }
        let timeout = self.remaining_write()?;
        self.event.reset()?;
        let mut ov = OVERLAPPED {
            hEvent: self.event.0,
            ..Default::default()
        };
        // SAFETY: data 与 ov 在 WriteFile / GetOverlappedResult 完成前一直活着。
        let res = unsafe { WriteFile(self.pipe, Some(data), None, Some(&mut ov)) };
        let written = match res {
            Ok(()) => {
                let mut transferred = 0u32;
                unsafe { GetOverlappedResult(self.pipe, &ov, &mut transferred, false) }
                    .map_err(to_io)?;
                transferred as usize
            }
            Err(e) if e.code() == HRESULT_IO_PENDING => {
                wait_overlapped(self.pipe, &mut ov, timeout)? as usize
            }
            Err(e) => return Err(to_io(e)),
        };
        if written == 0 {
            return Err(io::Error::new(
                io::ErrorKind::WriteZero,
                "控制管道写入 0 字节",
            ));
        }
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        // 命名管道的 `WriteFile` 已直接进内核缓冲，绝不调同步的 `FlushFileBuffers`，
        // 否则客户端不读回复时会绕过超时永久卡死服务端。
        Ok(())
    }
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
