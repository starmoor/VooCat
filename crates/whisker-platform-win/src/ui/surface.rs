//! Windows UI 表面绘制与显示器几何辅助：Per-Monitor DPI 换算、目标显示器工作区与 GDI/分层窗口贴图。

use std::{cell::RefCell, io, mem::size_of};

use whisker_render::{
    frame::Frame,
    ui::{PanelSurface, controls::render_panel_bg_with_backdrop},
};
use windows::Win32::Foundation::{COLORREF, HWND, POINT, RECT, SIZE};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BLENDFUNCTION, BeginPaint, DIB_RGB_COLORS, EndPaint,
    GetMonitorInfoW, HDC, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint, PAINTSTRUCT,
    SetDIBitsToDevice,
};
use windows::Win32::UI::HiDpi::{
    AdjustWindowRectExForDpi, GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetClientRect, GetCursorPos, SPI_GETWORKAREA, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
    SystemParametersInfoW, ULW_ALPHA, UpdateLayeredWindow, WINDOW_EX_STYLE, WINDOW_STYLE,
};

use super::theme;
use crate::{to_io, top_down_bgra_info};

thread_local! {
    /// 复用的 32 位 BGRA 临时缓冲，避免每次重绘面板或自绘控件重复堆分配。
    static BGRA_SCRATCH: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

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

/// 将不透明 RGBA `Frame` 直接经 `SetDIBitsToDevice` 贴到 GDI 设备上下文。
pub(crate) unsafe fn blit_frame(hdc: HDC, x: i32, y: i32, frame: &Frame) {
    let (Ok(w), Ok(h)) = (i32::try_from(frame.width), i32::try_from(frame.height)) else {
        return;
    };
    if w <= 0 || h <= 0 {
        return;
    }
    let len = match (w as usize)
        .checked_mul(h as usize)
        .and_then(|n| n.checked_mul(4))
    {
        Some(n) if n == frame.rgba.len() => n,
        _ => return,
    };
    let bmi = top_down_bgra_info(w, h);
    let _ = BGRA_SCRATCH.try_with(|cell| {
        if let Ok(mut buf) = cell.try_borrow_mut() {
            if buf.len() < len {
                buf.resize(len, 0);
            }
            frame.copy_as_bgra(&mut buf[..len]);
            // SAFETY: `buf[..len]` 与 `bmi` 尺寸严格匹配，`hdc` 在当前绘制期间有效。
            unsafe {
                let _ = SetDIBitsToDevice(
                    hdc,
                    x,
                    y,
                    frame.width,
                    frame.height,
                    0,
                    0,
                    0,
                    frame.height,
                    buf.as_ptr().cast(),
                    &bmi,
                    DIB_RGB_COLORS,
                );
            }
        }
    });
}

/// 在 `WM_PAINT` 中绘制整张面板背景（底色 + 分组卡片 + 分隔线 + 输入框描边）。
pub(crate) unsafe fn paint_panel_bg(hwnd: HWND, dpi: i32, surface: &PanelSurface<'_>) {
    unsafe { paint_panel_bg_with_backdrop(hwnd, dpi, surface, None) };
}

/// 在 `WM_PAINT` 中绘制带可选高斯模糊背板的面板背景。
pub(crate) unsafe fn paint_panel_bg_with_backdrop(
    hwnd: HWND,
    dpi: i32,
    surface: &PanelSurface<'_>,
    backdrop: Option<&Frame>,
) {
    let mut ps = PAINTSTRUCT::default();
    let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
    let mut rc = RECT::default();
    if !hdc.is_invalid() && unsafe { GetClientRect(hwnd, &mut rc).is_ok() } {
        let (pw, ph) = (
            rc.right.saturating_sub(rc.left).max(0) as u32,
            rc.bottom.saturating_sub(rc.top).max(0) as u32,
        );
        if let Some(f) = render_panel_bg_with_backdrop(
            pw,
            ph,
            dpi_scale(dpi),
            theme::current(),
            surface,
            backdrop,
        ) {
            unsafe { blit_frame(hdc, 0, 0, &f) };
        }
    }
    unsafe {
        let _ = EndPaint(hwnd, &ps);
    }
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

/// 将预乘 RGBA `Frame` 拷贝进预分配的 32 位自上而下 BGRA DIB 并经 `UpdateLayeredWindow` 提交上屏。
///
/// # Safety
/// `mem_dc` 必须已选中与 `bits` 匹配的 DIB，且 `bits` 至少包含 `frame.width * frame.height * 4` 字节。
pub(crate) unsafe fn present_layered(
    hwnd: HWND,
    mem_dc: HDC,
    bits: *mut core::ffi::c_void,
    frame: &Frame,
    pos: Option<(i32, i32)>,
) -> io::Result<()> {
    let (Ok(w), Ok(h)) = (i32::try_from(frame.width), i32::try_from(frame.height)) else {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "帧尺寸超出 Win32 范围",
        ));
    };
    let len = (w as usize)
        .checked_mul(h as usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "帧字节数溢出"))?;
    if frame.rgba.len() != len || bits.is_null() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "帧缓冲与 DIB 尺寸不匹配",
        ));
    }
    // SAFETY: 由调用方保证 bits 指向足够大的可写 DIB 像素区。
    let dst = unsafe { std::slice::from_raw_parts_mut(bits as *mut u8, len) };
    frame.copy_as_bgra(dst);
    let size = SIZE { cx: w, cy: h };
    let src = POINT { x: 0, y: 0 };
    let dst_pt = pos.map(|(x, y)| POINT { x, y });
    let blend = BLENDFUNCTION {
        BlendOp: AC_SRC_OVER as u8,
        BlendFlags: 0,
        SourceConstantAlpha: 255,
        AlphaFormat: AC_SRC_ALPHA as u8,
    };
    // SAFETY: hwnd 与 mem_dc 在调用期间有效。
    unsafe {
        UpdateLayeredWindow(
            hwnd,
            None,
            dst_pt.as_ref().map(|p| p as *const POINT),
            Some(&size),
            Some(mem_dc),
            Some(&src),
            COLORREF(0),
            Some(&blend),
            ULW_ALPHA,
        )
        .map_err(to_io)
    }
}
