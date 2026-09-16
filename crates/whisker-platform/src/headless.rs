//! Headless 平台：不碰 OS 的占位实现，给测试与非 Windows 目标用。

use crate::info::{MemoryInfo, SessionInfo};
use crate::platform::Platform;
use whisker_core::time::UnixMs;

#[derive(Debug, Clone, Copy, Default)]
pub struct HeadlessPlatform;

impl Platform for HeadlessPlatform {
    fn name(&self) -> &'static str {
        "headless"
    }

    fn session(&self) -> std::io::Result<SessionInfo> {
        Ok(SessionInfo {
            id: 0,
            interactive: false,
            elevated: false,
        })
    }

    fn memory(&self) -> std::io::Result<MemoryInfo> {
        Ok(MemoryInfo::default())
    }

    fn local_offset_secs(&self, _unix: UnixMs) -> i32 {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headless_is_usable() {
        let p = HeadlessPlatform;
        assert!(!p.session().unwrap().interactive);
        assert_eq!(p.local_offset_secs(UnixMs(0)), 0);
    }
}
