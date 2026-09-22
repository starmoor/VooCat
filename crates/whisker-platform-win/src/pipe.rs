//! 实例控制管道：`\\.\pipe\voocat-<id>`，一行请求换一行回复，都以 `\n` 结尾。
//! 第一个建出管道的实例才持有这个 id，所以同一个 id 天生只能起一个实例。
//! 命令行的 status、stop、shot 靠它跨会话与实例对话，命令全表在运行时的 `control` 里。

use std::io;

use windows::Win32::Foundation::{CloseHandle, GENERIC_READ, GENERIC_WRITE, HANDLE};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_MODE,
    FlushFileBuffers, OPEN_EXISTING, PIPE_ACCESS_DUPLEX, ReadFile, WriteFile,
};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE, PIPE_TYPE_BYTE,
    PIPE_WAIT,
};
use windows::core::{HRESULT, PCWSTR};

use crate::{to_io, to_wide};

/// 一行请求或回复的上限，超出直接断开，防止内存被撑爆。
const MAX_LINE: usize = 64 * 1024;
/// Win32 错误 ERROR_PIPE_CONNECTED 包成 HRESULT 后的值。
const HRESULT_FROM_ERROR_PIPE_CONNECTED: HRESULT = HRESULT(0x8007_0000u32 as i32 | 535);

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
        // 只放行本用户、SYSTEM 与管理员。查不到自己的 SID 时退回系统默认。
        let security = crate::security::PipeSecurity::for_current_user_or_owner()?;
        let handle = unsafe {
            CreateNamedPipeW(
                PCWSTR(name.as_ptr()),
                PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE,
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

impl whisker_platform::platform::ControlListener for PipeServer {
    /// 阻塞循环，每条请求交给 handler。只有出错才返回。
    /// 等连接、读请求都没有超时，而且只有一个管道实例：客户端连上却不发话，循环就一直卡在它身上，
    /// 这期间别的命令全都连不上。
    fn serve(
        self: Box<Self>,
        handler: whisker_platform::platform::ControlHandler,
    ) -> io::Result<()> {
        let pipe = HANDLE(self.raw as *mut core::ffi::c_void);
        let handler = &handler;
        loop {
            // SAFETY: 同步句柄，阻塞到有客户端连上。
            if let Err(e) = unsafe { ConnectNamedPipe(pipe, None) } {
                // 客户端抢在 Connect 之前连上了，照常服务。
                if e.code() != HRESULT_FROM_ERROR_PIPE_CONNECTED {
                    return Err(to_io(e));
                }
            }
            let reply = read_line(pipe).map(|line| handler(&line));
            if let Ok(reply) = &reply {
                let _ = write_line(pipe, reply);
            }
            // SAFETY: pipe 是有效的管道句柄。
            unsafe {
                let _ = FlushFileBuffers(pipe);
                let _ = DisconnectNamedPipe(pipe);
            }
        }
    }
}

/// 当客户端：连上去问一句，等回复。会一直阻塞到对端回话或断开，超时由调用方兜。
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
            FILE_FLAGS_AND_ATTRIBUTES(0),
            None,
        )
        .map_err(to_io)?
    };
    let reply = write_line(pipe, line).and_then(|()| read_line(pipe));
    // SAFETY: pipe 是有效的文件句柄。
    unsafe {
        let _ = CloseHandle(pipe);
    }
    reply
}

fn read_line(pipe: HANDLE) -> io::Result<String> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 2048];
    loop {
        let mut read = 0u32;
        // SAFETY: chunk 与 read 都是本栈帧上的可写内存。
        unsafe { ReadFile(pipe, Some(&mut chunk), Some(&mut read), None) }.map_err(to_io)?;
        if read == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..read as usize]);
        if buf.contains(&b'\n') {
            break;
        }
        if buf.len() > MAX_LINE {
            return Err(io::Error::other("控制管道的一行超过上限"));
        }
    }
    let end = buf.iter().position(|&b| b == b'\n').unwrap_or(buf.len());
    let line = String::from_utf8_lossy(&buf[..end]);
    Ok(line.trim_end_matches('\r').to_string())
}

fn write_line(pipe: HANDLE, line: &str) -> io::Result<()> {
    let bytes = line.as_bytes();
    if bytes.len() + 1 > MAX_LINE {
        return Err(io::Error::other("控制管道的一行超过上限"));
    }
    let mut written = 0usize;
    while written < bytes.len() {
        let mut n = 0u32;
        // SAFETY: 只读切片，n 是本栈帧上的可写内存。
        unsafe { WriteFile(pipe, Some(&bytes[written..]), Some(&mut n), None) }.map_err(to_io)?;
        if n == 0 {
            return Err(io::Error::other("控制管道写入 0 字节"));
        }
        written += n as usize;
    }
    let mut n = 0u32;
    // SAFETY: 同上。
    unsafe { WriteFile(pipe, Some(b"\n"), Some(&mut n), None) }.map_err(to_io)?;
    Ok(())
}
