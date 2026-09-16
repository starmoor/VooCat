//! WinPlatform：把会话、内存、时区拼起来交给 Platform trait。后续的窗口、钩子、电源也挂在这里。

use std::io;

use whisker_core::time::UnixMs;
use whisker_platform::info::{MemoryInfo, SessionInfo};
use whisker_platform::platform::Platform;

use crate::{memory, session, timezone};

#[derive(Debug, Clone, Copy, Default)]
pub struct WinPlatform;

impl Platform for WinPlatform {
    fn name(&self) -> &'static str {
        "windows"
    }

    fn session(&self) -> io::Result<SessionInfo> {
        session::session_info()
    }

    fn memory(&self) -> io::Result<MemoryInfo> {
        memory::memory_info()
    }

    fn local_offset_secs(&self, unix: UnixMs) -> i32 {
        timezone::local_offset_secs(unix)
    }
}
