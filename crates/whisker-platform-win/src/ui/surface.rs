//! Windows UI 表面绘制与显示器几何辅助：Per-Monitor DPI 换算、目标显示器工作区与 GDI/分层窗口贴图。

use std::{cell::RefCell, io};

use whisker_render::{
    frame::Frame,
    ui::{PanelSurface, colorref, controls::render_panel_bg_with_backdrop},
};
use windows::Win32::Foundation::{COLORREF, HWND, POINT, RECT, SIZE};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BLENDFUNCTION, BeginPaint, BitBlt, CreateCompatibleDC,
    CreateDIBSection, DIB_RGB_COLORS, DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_SINGLELINE,
    DT_VCENTER, DeleteDC, DeleteObject, EndPaint, HDC, HFONT, HGDIOBJ, PAINTSTRUCT, SRCCOPY,
    SelectObject, SetDIBitsToDevice,
};
use windows::Win32::UI::Controls::{
    CloseThemeData, DTT_COMPOSITED, DTT_TEXTCOLOR, DTTOPTS, DrawThemeTextEx, OpenThemeData,
};
use windows::Win32::UI::WindowsAndMessaging::{GetClientRect, ULW_ALPHA, UpdateLayeredWindow};
use windows::core::w;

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

/// 合成到 32 位 Acrylic DIB 上的单段 ClearType 文字描述（物理像素矩形）。
pub(crate) struct CompositedLabel<'a> {
    pub(crate) rect: RECT,
    pub(crate) font: HFONT,
    pub(crate) color: [u8; 4],
    pub(crate) text: &'a str,
    pub(crate) flags: u32,
}

impl<'a> CompositedLabel<'a> {
    pub(crate) fn left(rect: RECT, font: HFONT, color: [u8; 4], text: &'a str) -> Self {
        Self {
            rect,
            font,
            color,
            text,
            flags: (DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS).0,
        }
    }
}

/// 将带透明 Alpha 的预乘 RGBA `Frame` 与多段 `DrawThemeTextEx(DTT_COMPOSITED)` 文字一次性合成到 `hdc`。
/// 用于 Win11 DWM Acrylic 表面，避免普通 GDI `DrawTextW` 打穿 Alpha 导致文字发虚或消失。
pub(crate) unsafe fn paint_composited_frame(
    hwnd: HWND,
    hdc: HDC,
    frame: &Frame,
    labels: &[CompositedLabel<'_>],
) -> bool {
    let (Ok(w), Ok(h)) = (i32::try_from(frame.width), i32::try_from(frame.height)) else {
        return false;
    };
    if w <= 0 || h <= 0 {
        return false;
    }
    let len = match (w as usize)
        .checked_mul(h as usize)
        .and_then(|n| n.checked_mul(4))
    {
        Some(n) if n == frame.rgba.len() => n,
        _ => return false,
    };
    let htheme = unsafe { OpenThemeData(Some(hwnd), w!("WINDOW")) };
    if htheme.is_invalid() {
        return false;
    }
    let mem_dc = unsafe { CreateCompatibleDC(Some(hdc)) };
    if mem_dc.is_invalid() {
        unsafe {
            let _ = CloseThemeData(htheme);
        }
        return false;
    }
    let bmi = top_down_bgra_info(w, h);
    let mut bits: *mut core::ffi::c_void = core::ptr::null_mut();
    let hbmp = unsafe {
        CreateDIBSection(Some(mem_dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0).unwrap_or_default()
    };
    if hbmp.is_invalid() || bits.is_null() {
        unsafe {
            let _ = DeleteDC(mem_dc);
            let _ = CloseThemeData(htheme);
        }
        return false;
    }
    // SAFETY: `CreateDIBSection` 分配了 `w * h * 4` 字节的 32 位 BGRA 缓冲。
    let dst = unsafe { std::slice::from_raw_parts_mut(bits.cast::<u8>(), len) };
    frame.copy_as_bgra(dst);
    let old_bmp = unsafe { SelectObject(mem_dc, HGDIOBJ(hbmp.0)) };
    for label in labels {
        if label.text.is_empty() {
            continue;
        }
        let mut rc = label.rect;
        let wide: Vec<u16> = label.text.encode_utf16().collect();
        let opts = DTTOPTS {
            dwSize: std::mem::size_of::<DTTOPTS>() as u32,
            dwFlags: DTT_COMPOSITED | DTT_TEXTCOLOR,
            crText: COLORREF(colorref(label.color)),
            ..Default::default()
        };
        unsafe {
            let old_font = if !label.font.is_invalid() {
                SelectObject(mem_dc, HGDIOBJ(label.font.0))
            } else {
                HGDIOBJ::default()
            };
            let _ = DrawThemeTextEx(
                htheme,
                mem_dc,
                0,
                0,
                &wide,
                windows::Win32::Graphics::Gdi::DRAW_TEXT_FORMAT(label.flags),
                &mut rc,
                Some(&opts),
            );
            if !old_font.is_invalid() {
                SelectObject(mem_dc, old_font);
            }
        }
    }
    unsafe {
        let _ = BitBlt(hdc, 0, 0, w, h, Some(mem_dc), 0, 0, SRCCOPY);
        if !old_bmp.is_invalid() {
            SelectObject(mem_dc, old_bmp);
        }
        let _ = DeleteObject(HGDIOBJ(hbmp.0));
        let _ = DeleteDC(mem_dc);
        let _ = CloseThemeData(htheme);
    }
    true
}
