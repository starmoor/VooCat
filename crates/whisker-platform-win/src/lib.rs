//! Windows 平台实现：会话与权限、内存、时区。非 Windows 目标上整个 crate 为空，靠 cfg 隔离。
#![cfg(windows)]

mod memory;
mod platform;
mod session;
mod timezone;

pub use platform::WinPlatform;

/// windows crate 的错误转成 io::Error，保留 HRESULT 文本。
pub(crate) fn to_io(e: windows::core::Error) -> std::io::Error {
    std::io::Error::other(e.to_string())
}
