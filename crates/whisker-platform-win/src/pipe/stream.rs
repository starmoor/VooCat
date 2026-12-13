//! 命名管道的单次重叠 IO 事件封装、超时等待与带整段截止时间的双工字节流。

use std::{
    io::{self, Read, Write},
    time::{Duration, Instant},
};

use windows::Win32::Foundation::{
    CloseHandle, ERROR_BROKEN_PIPE, ERROR_IO_PENDING, HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows::Win32::Storage::FileSystem::{ReadFile, WriteFile};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows::Win32::System::Threading::{CreateEventW, ResetEvent, WaitForSingleObject};
use windows::core::HRESULT;

use crate::to_io;

pub(super) const HRESULT_IO_PENDING: HRESULT =
    HRESULT(0x8007_0000u32 as i32 | ERROR_IO_PENDING.0 as i32);
const HRESULT_BROKEN_PIPE: HRESULT = HRESULT(0x8007_0000u32 as i32 | ERROR_BROKEN_PIPE.0 as i32);

/// 手动重置事件句柄，供单次重叠 IO 等待超时用。
pub(super) struct IoEvent(pub(super) HANDLE);

impl IoEvent {
    pub(super) fn new() -> io::Result<IoEvent> {
        // SAFETY: 创建匿名手动重置事件。
        let h = unsafe { CreateEventW(None, true, false, None) }.map_err(to_io)?;
        Ok(IoEvent(h))
    }

    pub(super) fn reset(&self) -> io::Result<()> {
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
pub(super) fn wait_overlapped(
    pipe: HANDLE,
    ov: &mut OVERLAPPED,
    timeout: Duration,
) -> io::Result<u32> {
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
pub(super) struct PipeStream {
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
    pub(super) fn new(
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
    pub(super) fn wait_client_close(&mut self, timeout: Duration) {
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
