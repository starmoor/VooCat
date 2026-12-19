//! 显示器几何与 Per-Monitor DPI 换算辅助：窗口外框尺寸、工作区居中钳制与 DPI 查询。

use std::mem::size_of;

use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint,
};
use windows::Win32::UI::HiDpi::{
    AdjustWindowRectExForDpi, GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, SPI_GETWORKAREA, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
    WINDOW_EX_STYLE, WINDOW_STYLE,
};

/// 将逻辑客户区尺寸按指定 DPI 与窗口样式换算为包含标题栏与边框的物理外框尺寸。
pub(crate) fn outer_size_for_client(
    logical_w: i32,
    logical_h: i32,
    style: WINDOW_STYLE,
    ex_style: WINDOW_EX_STYLE,
    dpi: i32,
) -> (i32, i32) {
    let mut rc = RECT {
        left: 0,
        top: 0,
        right: scale_dpi(logical_w, dpi),
        bottom: scale_dpi(logical_h, dpi),
    };
    // SAFETY: `rc` 为本栈帧可写矩形。
    unsafe {
        let _ = AdjustWindowRectExForDpi(&mut rc, style, false, ex_style, dpi.max(96) as u32);
    }
    (
        rc.right.saturating_sub(rc.left).max(1),
        rc.bottom.saturating_sub(rc.top).max(1),
    )
}

/// 将物理窗口左上角钳制到目标显示器工作区内。
pub(crate) fn clamp_to_work(x: i32, y: i32, w: i32, h: i32, work: RECT) -> (i32, i32) {
    let max_x = work.right.saturating_sub(w).max(work.left);
    let max_y = work.bottom.saturating_sub(h).max(work.top);
    (x.clamp(work.left, max_x), y.clamp(work.top, max_y))
}

/// 计算物理窗口在目标显示器工作区内的居中位置。
pub(crate) fn center_in_work(w: i32, h: i32, work: RECT) -> (i32, i32) {
    let cx = work
        .left
        .saturating_add(work.right.saturating_sub(work.left).saturating_sub(w) / 2);
    let cy = work
        .top
        .saturating_add(work.bottom.saturating_sub(work.top).saturating_sub(h) / 2);
    clamp_to_work(cx, cy, w, h, work)
}

/// 读取当前光标所在显示器的 DPI 与工作区。
pub(crate) fn cursor_dpi_and_work() -> (i32, RECT) {
    let mut pt = POINT::default();
    // SAFETY: 只读光标坐标，失败回退 (0, 0)。
    unsafe {
        let _ = GetCursorPos(&mut pt);
    }
    (dpi_for_point(pt.x, pt.y), work_area_for_point(pt.x, pt.y))
}

/// 将逻辑像素按指定 DPI（96 为 1.0）四舍五入换算为物理像素。
pub(crate) fn scale_dpi(logical: i32, dpi: i32) -> i32 {
    let d = dpi.max(96);
    if logical >= 0 {
        ((i64::from(logical) * i64::from(d) + 48) / 96) as i32
    } else {
        -(((i64::from(-logical) * i64::from(d) + 48) / 96) as i32)
    }
}

/// 将整数 DPI 转为浮点缩放因子（至少 1.0）。
pub(crate) fn dpi_scale(dpi: i32) -> f32 {
    dpi.max(96) as f32 / 96.0
}

/// 查询指定窗口所在显示器的有效 DPI（至少 96）。
pub(crate) fn dpi_for_window(hwnd: HWND) -> i32 {
    if hwnd.is_invalid() {
        96
    } else {
        (unsafe { GetDpiForWindow(hwnd) } as i32).max(96)
    }
}

/// 查询给定物理屏幕坐标所在显示器的有效 DPI（至少 96）。
pub(crate) fn dpi_for_point(x: i32, y: i32) -> i32 {
    let pt = POINT { x, y };
    unsafe {
        let mon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        let (mut dx, mut dy) = (96u32, 96u32);
        if !mon.is_invalid() && GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy).is_ok() {
            (dx as i32).max(96)
        } else {
            96
        }
    }
}

/// 查询给定物理屏幕坐标所在显示器的工作区（避开任务栏）；失败回退主屏工作区。
pub(crate) fn work_area_for_point(x: i32, y: i32) -> RECT {
    let pt = POINT { x, y };
    // SAFETY: 结构体已初始化 cbSize，仅执行只读查询。
    unsafe {
        let mon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        if !mon.is_invalid() {
            let mut mi = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if GetMonitorInfoW(mon, &mut mi).as_bool() {
                return mi.rcWork;
            }
        }
        let mut work = RECT::default();
        let _ = SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some((&mut work as *mut RECT).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
        work
    }
}
