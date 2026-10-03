//! Windows 平台实现：窗口与消息泵、显示器、光标、控制管道、截屏、会话、内存、时区。
//! 非 Windows 目标上整个 crate 为空，靠 cfg 隔离。
#![cfg(windows)]

mod autostart;
mod capture;
mod debug_window;
mod desktop;
mod focus;
mod hooks;
mod idle;
mod input;
mod locks;
mod memory;
mod monitors;
mod onboard_input;
mod pipe;
mod platform;
mod security;
mod session;
mod settings_dialog;
mod timezone;
mod tray;
pub mod window;

pub use capture::capture_region;
pub use monitors::monitors;
pub use pipe::{pipe_name, request};
pub use platform::WinPlatform;

/// windows crate 的错误转成 io::Error。windows 0.101 的 From 实现会拆出 Win32 错误码，
/// io::Error::kind 才认得它；命令行靠 NotFound 判断实例没在跑，包成 other 就丢了退出码 4。
pub(crate) fn to_io(e: windows::core::Error) -> std::io::Error {
    e.into()
}

/// Rust 字符串转成以 0 结尾的 UTF-16，Win32 的宽字符接口都要这个。
pub(crate) fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}
