//! 设置面板左侧 macOS 15 Sequoia 导航边栏：Win11 原生实时 Acrylic 磨砂底板（Win10 自动回退纯色）、5 分类纯色强调胶囊与带 Alpha 通道的 ClearType 文字绘制。

use std::mem::size_of;

use whisker_render::{
    canvas::Canvas,
    frame::Frame,
    ui::{Theme, UiRect, colorref, primitives::draw_rounded_fill},
};
use windows::Win32::Foundation::{COLORREF, HWND, RECT};
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DT_END_ELLIPSIS, DT_LEFT,
    DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, DeleteDC, DeleteObject, DrawTextW, HDC, HGDIOBJ,
    SRCCOPY, SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
};
use windows::Win32::UI::Controls::{
    CloseThemeData, DTT_COMPOSITED, DTT_TEXTCOLOR, DTTOPTS, DrawThemeTextEx, OpenThemeData,
};
use windows::core::w;

use crate::{
    top_down_bgra_info,
    ui::{blit_frame, dpi_scale, scale_dpi, theme, widgets::composite_premul_over},
};

use super::controls::FontHandles;

pub(super) const SIDEBAR_W: i32 = 176;
const ITEM_X: i32 = 12;
const ITEM_W: i32 = 152;
const ITEM_H: i32 = 30;
const ITEM_TOP_Y: i32 = 18;
const ITEM_STEP_Y: i32 = 34;
const ITEM_PAD_X: i32 = 12;
const ITEM_RADIUS: f32 = 6.0;

pub(super) const PAGE_COUNT: usize = 7;
pub(super) const PAGE_TITLES: [&str; PAGE_COUNT] = [
    "陪伴与行为",
    "外观与天气",
    "声音与白噪音",
    "对话与 Mod",
    "高级与数据",
    "专注与提醒",
    "软件更新",
];

/// 按客户区物理坐标检测是否命中侧边栏某一项导航胶囊。
pub(super) fn hit_test(px: i32, py: i32, dpi: i32) -> Option<usize> {
    let x0 = scale_dpi(ITEM_X, dpi);
    let x1 = scale_dpi(ITEM_X + ITEM_W, dpi);
    if px < x0 || px >= x1 {
        return None;
    }
    for i in 0..PAGE_COUNT {
        let y0 = scale_dpi(ITEM_TOP_Y + (i as i32) * ITEM_STEP_Y, dpi);
        let y1 = scale_dpi(ITEM_TOP_Y + (i as i32) * ITEM_STEP_Y + ITEM_H, dpi);
        if py >= y0 && py < y1 {
            return Some(i);
        }
    }
    None
}

/// 绘制整窗背景与左侧边栏：
/// - `acrylic = true` 时，侧边栏背景透明清零让 Win11 DWM 实时 Acrylic 透出，并用 `DrawThemeTextEx(DTT_COMPOSITED)` 写入完整 Alpha 的 ClearType 文字；
/// - `acrylic = false`（Win10 或主题句柄不可用）时，回退纯色 `t.sidebar_bg` 与标准 `DrawTextW`。
#[allow(clippy::too_many_arguments)]
pub(super) unsafe fn paint_frame_and_sidebar(
    hdc: HDC,
    hwnd: HWND,
    frame: &mut Frame,
    dpi: i32,
    t: &Theme,
    active: usize,
    hovered: Option<usize>,
    acrylic: bool,
    fonts: FontHandles,
) {
    let scale = dpi_scale(dpi);
    let sw = (scale_dpi(SIDEBAR_W, dpi) as u32).min(frame.width);
    if sw == 0 || frame.height == 0 {
        unsafe { blit_frame(hdc, 0, 0, frame) };
        return;
    }

    if unsafe {
        paint_composited_sidebar(
            hdc, hwnd, frame, sw, dpi, scale, t, active, hovered, acrylic, fonts,
        )
    } {
        return;
    }

    // 极端回退（仅当 OpenThemeData/DIB 失败时）：不透明底色 + 标准 DrawTextW。
    paint_opaque_sidebar_bg(frame, sw, scale, t, active, hovered);
    unsafe {
        blit_frame(hdc, 0, 0, frame);
        draw_sidebar_labels(hdc, dpi, fonts, active);
    }
}

/// 统一 32 位预乘 DIB + `DrawThemeTextEx(DTT_COMPOSITED)` 绘制左侧边栏：
/// - `acrylic = true`：背景为 `[0, 0, 0, 0]` 透明玻璃让 DWM 实时磨砂透出；
/// - `acrylic = false`：背景填满不透明 `t.sidebar_bg`（`alpha = 255`），杜绝 GDI `DrawTextW` 打穿 Alpha 产生文字白块。
#[allow(clippy::too_many_arguments)]
unsafe fn paint_composited_sidebar(
    hdc: HDC,
    hwnd: HWND,
    frame: &Frame,
    sw: u32,
    dpi: i32,
    scale: f32,
    t: &Theme,
    active: usize,
    hovered: Option<usize>,
    acrylic: bool,
    fonts: FontHandles,
) -> bool {
    let (Ok(sw_i), Ok(ph_i)) = (i32::try_from(sw), i32::try_from(frame.height)) else {
        return false;
    };
    let htheme = unsafe { OpenThemeData(Some(hwnd), w!("WINDOW")) };
    if htheme.is_invalid() {
        return false;
    }

    // 1. 先贴右侧内容区（随后左栏 `BitBlt(SRCCOPY)` 会把 `0..sw` 完整覆写为带精确 Alpha 的 32 位侧边栏）。
    unsafe { blit_frame(hdc, 0, 0, frame) };

    // 2. 构建左侧预乘 RGBA 帧（磨砂模式透明清零，纯色模式填满 `t.sidebar_bg`）。
    let mut slice = Frame::empty(sw, frame.height);
    let swu = sw as usize;
    if !acrylic {
        let sep_color = if t.is_dark() {
            blend_over(t.sidebar_bg, [255, 255, 255, 22])
        } else {
            [223, 223, 228, 255]
        };
        for y in 0..frame.height as usize {
            for x in 0..swu {
                let p = (y * swu + x) * 4;
                let c = if x + 1 == swu {
                    sep_color
                } else {
                    t.sidebar_bg
                };
                slice.rgba[p..p + 4].copy_from_slice(&c);
            }
        }
        if let Some(overlay) = render_pills_overlay(sw, frame.height, scale, t, active, hovered) {
            composite_premul_over(&mut slice, &overlay);
        }
    } else {
        let sep_color = if t.is_dark() {
            [255, 255, 255, 28]
        } else {
            [0, 0, 0, 24]
        };
        let sep_premul = [
            ((sep_color[0] as u16 * sep_color[3] as u16 + 127) / 255) as u8,
            ((sep_color[1] as u16 * sep_color[3] as u16 + 127) / 255) as u8,
            ((sep_color[2] as u16 * sep_color[3] as u16 + 127) / 255) as u8,
            sep_color[3],
        ];
        for y in 0..frame.height as usize {
            let p = (y * swu + swu - 1) * 4;
            slice.rgba[p..p + 4].copy_from_slice(&sep_premul);
        }
        if let Some(overlay) = render_pills_overlay(sw, frame.height, scale, t, active, hovered) {
            for y in 0..frame.height as usize {
                for x in 0..swu.saturating_sub(1) {
                    let p = (y * swu + x) * 4;
                    if overlay.rgba[p + 3] > 0 {
                        slice.rgba[p..p + 4].copy_from_slice(&overlay.rgba[p..p + 4]);
                    }
                }
            }
        }
    }

    // 3. 创建 32 位自上而下 DIB，拷贝预乘 BGRA，再用 `DrawThemeTextEx(DTT_COMPOSITED)` 绘制带 Alpha 通道的文字。
    let mem_dc = unsafe { CreateCompatibleDC(Some(hdc)) };
    if mem_dc.is_invalid() {
        unsafe {
            let _ = CloseThemeData(htheme);
        }
        return false;
    }
    let bmi = top_down_bgra_info(sw_i, ph_i);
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

    let len = swu * frame.height as usize * 4;
    // SAFETY: `CreateDIBSection` 分配了 `sw_i * ph_i * 4` 字节的 32 位 BGRA 缓冲区。
    let dst = unsafe { std::slice::from_raw_parts_mut(bits.cast::<u8>(), len) };
    slice.copy_as_bgra(dst);

    let old_bmp = unsafe { SelectObject(mem_dc, HGDIOBJ(hbmp.0)) };
    let fmt = DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS;
    for (i, title) in PAGE_TITLES.iter().enumerate() {
        let is_active = i == active;
        let font = if is_active {
            fonts.semibold
        } else {
            fonts.body
        };
        let fg = if is_active {
            t.text_on_accent
        } else {
            t.text_primary
        };
        let mut rc = RECT {
            left: scale_dpi(ITEM_X + ITEM_PAD_X, dpi),
            top: scale_dpi(ITEM_TOP_Y + (i as i32) * ITEM_STEP_Y, dpi),
            right: scale_dpi(ITEM_X + ITEM_W - ITEM_PAD_X, dpi),
            bottom: scale_dpi(ITEM_TOP_Y + (i as i32) * ITEM_STEP_Y + ITEM_H, dpi),
        };
        let wide: Vec<u16> = title.encode_utf16().collect();
        let opts = DTTOPTS {
            dwSize: size_of::<DTTOPTS>() as u32,
            dwFlags: DTT_COMPOSITED | DTT_TEXTCOLOR,
            crText: COLORREF(colorref(fg)),
            ..Default::default()
        };
        unsafe {
            let old_font = SelectObject(mem_dc, HGDIOBJ(font.0));
            let _ = DrawThemeTextEx(htheme, mem_dc, 0, 0, &wide, fmt, &mut rc, Some(&opts));
            if !old_font.is_invalid() {
                SelectObject(mem_dc, old_font);
            }
        }
    }

    unsafe {
        let _ = BitBlt(hdc, 0, 0, sw_i, ph_i, Some(mem_dc), 0, 0, SRCCOPY);
        if !old_bmp.is_invalid() {
            SelectObject(mem_dc, old_bmp);
        }
        let _ = DeleteObject(HGDIOBJ(hbmp.0));
        let _ = DeleteDC(mem_dc);
        let _ = CloseThemeData(htheme);
    }
    true
}

fn render_pills_overlay(
    sw: u32,
    ph: u32,
    scale: f32,
    t: &Theme,
    active: usize,
    hovered: Option<usize>,
) -> Option<Frame> {
    let mut cv = Canvas::new_pixels(sw, ph, scale)?;
    let hover_color = if t.is_dark() {
        [255, 255, 255, 18]
    } else {
        [0, 0, 0, 14]
    };
    for i in 0..PAGE_COUNT {
        let fill = if i == active {
            Some(t.accent)
        } else if hovered == Some(i) {
            Some(hover_color)
        } else {
            None
        };
        if let Some(color) = fill {
            let y = (ITEM_TOP_Y + (i as i32) * ITEM_STEP_Y) as f32;
            draw_rounded_fill(
                &mut cv,
                UiRect::new(ITEM_X as f32, y, ITEM_W as f32, ITEM_H as f32),
                ITEM_RADIUS,
                color,
            );
        }
    }
    let overlay = cv.into_frame();
    (overlay.width == sw && overlay.height == ph).then_some(overlay)
}

fn paint_opaque_sidebar_bg(
    frame: &mut Frame,
    sw: u32,
    scale: f32,
    t: &Theme,
    active: usize,
    hovered: Option<usize>,
) {
    let sep_color = if t.is_dark() {
        blend_over(t.sidebar_bg, [255, 255, 255, 22])
    } else {
        [223, 223, 228, 255]
    };
    let w = frame.width as usize;
    let swu = sw as usize;
    for y in 0..frame.height as usize {
        let row = y * w;
        for x in 0..swu {
            let color = if x + 1 == swu {
                sep_color
            } else {
                t.sidebar_bg
            };
            frame.rgba[(row + x) * 4..][..4].copy_from_slice(&color);
        }
    }
    if let Some(overlay) = render_pills_overlay(sw, frame.height, scale, t, active, hovered) {
        let mut slice = Frame::empty(sw, frame.height);
        for y in 0..frame.height as usize {
            let dst = y * swu * 4;
            let src = y * w * 4;
            slice.rgba[dst..dst + swu * 4].copy_from_slice(&frame.rgba[src..src + swu * 4]);
        }
        composite_premul_over(&mut slice, &overlay);
        for y in 0..frame.height as usize {
            let src = y * swu * 4;
            let dst = y * w * 4;
            frame.rgba[dst..dst + swu * 4].copy_from_slice(&slice.rgba[src..src + swu * 4]);
        }
    }
}

unsafe fn draw_sidebar_labels(hdc: HDC, dpi: i32, fonts: FontHandles, active: usize) {
    let t = theme::current();
    let fmt = DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS;
    unsafe { SetBkMode(hdc, TRANSPARENT) };
    for (i, title) in PAGE_TITLES.iter().enumerate() {
        let is_active = i == active;
        let font = if is_active {
            fonts.semibold
        } else {
            fonts.body
        };
        let fg = if is_active {
            t.text_on_accent
        } else {
            t.text_primary
        };
        let mut rc = RECT {
            left: scale_dpi(ITEM_X + ITEM_PAD_X, dpi),
            top: scale_dpi(ITEM_TOP_Y + (i as i32) * ITEM_STEP_Y, dpi),
            right: scale_dpi(ITEM_X + ITEM_W - ITEM_PAD_X, dpi),
            bottom: scale_dpi(ITEM_TOP_Y + (i as i32) * ITEM_STEP_Y + ITEM_H, dpi),
        };
        let mut wide: Vec<u16> = title.encode_utf16().collect();
        unsafe {
            let old = SelectObject(hdc, HGDIOBJ(font.0));
            SetTextColor(hdc, COLORREF(colorref(fg)));
            let _ = DrawTextW(hdc, &mut wide, &mut rc, fmt);
            if !old.is_invalid() {
                SelectObject(hdc, old);
            }
        }
    }
}

fn blend_over(dst: [u8; 4], src: [u8; 4]) -> [u8; 4] {
    let a = src[3] as u16;
    let inv = 255 - a;
    [
        ((src[0] as u16 * a + dst[0] as u16 * inv + 127) / 255) as u8,
        ((src[1] as u16 * a + dst[1] as u16 * inv + 127) / 255) as u8,
        ((src[2] as u16 * a + dst[2] as u16 * inv + 127) / 255) as u8,
        255,
    ]
}
