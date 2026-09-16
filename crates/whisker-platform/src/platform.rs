//! Platform trait。内核只通过它拿事实，拿到的都是纯数据，失败走 io::Error。

use std::io;

use crate::info::{MemoryInfo, SessionInfo};
use whisker_core::time::UnixMs;

pub trait Platform: Send + Sync {
    /// 平台名，进日志用：`windows`、`macos`、`headless`。
    fn name(&self) -> &'static str;

    fn session(&self) -> io::Result<SessionInfo>;

    fn memory(&self) -> io::Result<MemoryInfo>;

    /// 某个墙钟时刻的本地时区偏移，单位秒。夏令时由平台处理。
    fn local_offset_secs(&self, unix: UnixMs) -> i32;
}
