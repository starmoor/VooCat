//! Headless 平台：不碰 OS 的占位实现，给测试与非 Windows 目标用。

use std::io;

use crate::info::{MemoryInfo, Monitor, SessionInfo};
use crate::platform::Platform;
use whisker_core::geom::{Point, Rect};
use whisker_core::time::UnixMs;

#[derive(Debug, Clone, Copy, Default)]
pub struct HeadlessPlatform;

impl Platform for HeadlessPlatform {
    fn name(&self) -> &'static str {
        "headless"
    }

    fn capabilities(&self) -> crate::capabilities::PlatformCapabilities {
        crate::capabilities::PlatformCapabilities::headless()
    }

    fn session(&self) -> io::Result<SessionInfo> {
        Ok(SessionInfo {
            id: 0,
            interactive: false,
            elevated: false,
        })
    }

    fn memory(&self) -> io::Result<MemoryInfo> {
        Ok(MemoryInfo::default())
    }

    fn local_offset_secs(&self, _unix: UnixMs) -> i32 {
        0
    }

    fn monitors(&self) -> io::Result<Vec<Monitor>> {
        Ok(vec![Monitor {
            bounds: Rect::new(0, 0, 1920, 1080),
            work: Rect::new(0, 0, 1920, 1040),
            primary: true,
        }])
    }

    fn cursor_pos(&self) -> io::Result<Point> {
        Ok(Point::new(0, 0))
    }

    /// 没有窗口可开。运行时在 headless 模式下不会调它。
    fn open_surface(
        &self,
        _pos: Point,
        _size: Point,
    ) -> io::Result<Box<dyn crate::surface::Surface>> {
        Err(io::Error::other("headless 平台没有窗口"))
    }

    fn open_control(&self, _id: &str) -> io::Result<Box<dyn crate::platform::ControlListener>> {
        Err(io::Error::other("headless 平台没有控制通道"))
    }

    fn control_request(&self, _id: &str, _line: &str) -> io::Result<String> {
        // 与 Windows 上一致：实例没在跑是 NotFound，命令行据此给退出码 4。
        Err(io::Error::new(
            io::ErrorKind::NotFound,
            "headless 平台没有控制通道",
        ))
    }

    fn capture_region(&self, _region: Rect) -> io::Result<whisker_render::frame::Frame> {
        Err(io::Error::other("headless 平台不能截屏"))
    }

    fn left_button_down(&self) -> io::Result<bool> {
        Ok(false)
    }

    fn foreground(&self) -> io::Result<Option<crate::info::ForegroundInfo>> {
        Ok(None)
    }

    fn focused_is_password(&self) -> io::Result<bool> {
        Ok(false)
    }

    fn visible_windows(&self) -> io::Result<Vec<crate::info::RawWindow>> {
        Ok(Vec::new())
    }

    fn last_input_ms(&self) -> io::Result<u64> {
        Ok(0)
    }

    fn boot_time(&self) -> io::Result<UnixMs> {
        Ok(UnixMs(0))
    }

    fn try_lock(&self, _name: &str) -> io::Result<Option<Box<dyn crate::platform::NamedLock>>> {
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headless_is_usable() {
        let p = HeadlessPlatform;
        assert_eq!(
            p.capabilities(),
            crate::capabilities::PlatformCapabilities::headless()
        );
        assert!(!p.session().unwrap().interactive);
        assert_eq!(p.local_offset_secs(UnixMs(0)), 0);
        assert_eq!(p.monitors().unwrap().len(), 1);
    }
}
