//! Windows 平台实现：窗口与消息泵、显示器、光标、控制管道、截屏、会话、内存、时区。
//! 非 Windows 目标上整个 crate 为空，靠 cfg 隔离。
#![cfg(windows)]

mod capture;
mod input;
mod memory;
mod monitors;
mod pipe;
mod platform;
mod session;
mod timezone;
pub mod window;

pub use capture::capture_region;
pub use monitors::monitors;
pub use pipe::{pipe_name, request};
pub use platform::WinPlatform;

/// windows crate 的错误转成 io::Error，保留 HRESULT 文本。
pub(crate) fn to_io(e: windows::core::Error) -> std::io::Error {
    std::io::Error::other(e.to_string())
}

/// Rust 字符串转成以 0 结尾的 UTF-16，Win32 的宽字符接口都要这个。
pub(crate) fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}
