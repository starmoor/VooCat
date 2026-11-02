//! 显示器：边界、工作区、哪块是主屏。坐标是物理像素，前提是进程已声明按显示器 DPI 感知。
//! 没有桌面的会话里可能一枚都枚举不到，返回空表，由调用方决定怎么办。

use std::{io, mem::size_of};

use whisker_core::geom::Rect;
use whisker_platform::info::Monitor;
use windows::Win32::Foundation::{LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO,
};
use windows::Win32::UI::WindowsAndMessaging::MONITORINFOF_PRIMARY;
use windows::core::BOOL;

pub fn monitors() -> io::Result<Vec<Monitor>> {
    // 必须先开启进程级 Per-Monitor V2 DPI 感知，否则在非 100% 缩放或 RDP 会话下
    // EnumDisplayMonitors / GetMonitorInfoW 返回的是被虚拟化缩水后的逻辑像素坐标。
    let _ = crate::window::init_dpi();
    let mut out: Vec<Monitor> = Vec::new();
    let data = LPARAM(&mut out as *mut Vec<Monitor> as isize);
    // SAFETY: data 指向栈上活着的 out，回调里只往它 push。
    let ok = unsafe { EnumDisplayMonitors(None, None, Some(enum_proc), data) };
    if !ok.as_bool() {
        return Err(io::Error::last_os_error());
    }
    Ok(out)
}

unsafe extern "system" fn enum_proc(
    hmonitor: HMONITOR,
    _hdc: HDC,
    _rect: *mut RECT,
    data: LPARAM,
) -> BOOL {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        // SAFETY: data 由 monitors() 构造，枚举期间 out 一直活着。
        let out = unsafe { &mut *(data.0 as *mut Vec<Monitor>) };
        let mut mi = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: `hmonitor` 由 `EnumDisplayMonitors` 传入，`mi.cbSize` 已初始化。
        if unsafe { GetMonitorInfoW(hmonitor, &mut mi) }.as_bool() {
            out.push(Monitor {
                bounds: to_rect(mi.rcMonitor),
                work: to_rect(mi.rcWork),
                primary: mi.dwFlags & MONITORINFOF_PRIMARY != 0,
            });
        }
        // 返回 TRUE 继续枚举。
        BOOL(1)
    }))
    .unwrap_or(BOOL(0))
}

fn to_rect(r: RECT) -> Rect {
    crate::rect_from_win32(r)
}
