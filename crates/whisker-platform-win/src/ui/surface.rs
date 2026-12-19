//! Windows UI 表面绘制与显示器几何辅助：Per-Monitor DPI 换算、目标显示器工作区与 GDI/分层窗口贴图。

use std::{cell::RefCell, io};

use whisker_render::{
    frame::Frame,
    ui::{PanelSurface, controls::render_panel_bg_with_backdrop},
};
use windows::Win32::Foundation::{COLORREF, HWND, POINT, RECT, SIZE};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BLENDFUNCTION, BeginPaint, DIB_RGB_COLORS, EndPaint, HDC,
    PAINTSTRUCT, SetDIBitsToDevice,
};
use windows::Win32::UI::WindowsAndMessaging::{GetClientRect, ULW_ALPHA, UpdateLayeredWindow};

use super::theme;
use crate::{to_io, top_down_bgra_info};

mod dpi;
pub(crate) use dpi::{
    center_in_work, clamp_to_work, cursor_dpi_and_work, dpi_for_point, dpi_for_window, dpi_scale,
    outer_size_for_client, scale_dpi, work_area_for_point,
};

thread_local! {
    /// 复用的 32 位 BGRA 临时缓冲，避免每次重绘面板或自绘控件重复堆分配。
    static BGRA_SCRATCH: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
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
