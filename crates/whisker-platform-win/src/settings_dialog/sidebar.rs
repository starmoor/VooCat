//! 设置面板左侧 macOS 15 Sequoia 导航边栏：窗口获焦时 80% 半透明高斯模糊底板、5 分类纯色强调胶囊与 ClearType 文字叠加。

use whisker_render::{
    canvas::Canvas,
    frame::Frame,
    ui::{Theme, UiRect, colorref, primitives::draw_rounded_fill},
};
use windows::Win32::Foundation::{COLORREF, RECT};
use windows::Win32::Graphics::Gdi::{
    DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, DrawTextW, HDC, HGDIOBJ,
    SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
};

use crate::ui::{dpi_scale, scale_dpi, theme, widgets::composite_premul_over};

use super::controls::FontHandles;

pub(super) const SIDEBAR_W: i32 = 176;
const ITEM_X: i32 = 12;
const ITEM_W: i32 = 152;
const ITEM_H: i32 = 30;
const ITEM_TOP_Y: i32 = 18;
const ITEM_STEP_Y: i32 = 34;
const ITEM_PAD_X: i32 = 12;
const ITEM_RADIUS: f32 = 6.0;
/// 窗口获焦时侧边栏底板的半透明度 80%（`0.80 * 255 = 204`），透出 20% 高斯模糊窗后内容。
const SIDEBAR_FROST_ALPHA: u8 = 204;

pub(super) const PAGE_COUNT: usize = 5;
pub(super) const PAGE_TITLES: [&str; PAGE_COUNT] = [
    "陪伴与行为",
    "外观与天气",
    "声音与白噪音",
    "对话与 Mod",
    "高级与数据",
];

/// 从整窗高斯模糊桌面背板中裁剪出左侧边栏条带，避免重绘时重复整窗拷贝。
pub(super) fn slice_sidebar_backdrop(full: &Frame, dpi: i32) -> Option<Frame> {
    let sw = (scale_dpi(SIDEBAR_W, dpi) as u32).min(full.width);
    if sw == 0 || full.height == 0 {
        return None;
    }
    let mut out = Frame::empty(sw, full.height);
    let fw = full.width as usize;
    let swu = sw as usize;
    for y in 0..full.height as usize {
        let src = y * fw * 4;
        let dst = y * swu * 4;
        out.rgba[dst..dst + swu * 4].copy_from_slice(&full.rgba[src..src + swu * 4]);
    }
    Some(out)
}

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

/// 将侧边栏底板（获焦时 80% 半透明叠加高斯模糊窗后背板，失焦时纯色底板）、1px 竖分隔线与 macOS 15 选中/悬停胶囊绘制到背景帧上。
pub(super) fn paint_sidebar_bg(
    frame: &mut Frame,
    dpi: i32,
    t: &Theme,
    active: usize,
    hovered: Option<usize>,
    window_active: bool,
    backdrop: Option<&Frame>,
) {
    let scale = dpi_scale(dpi);
    let sw = (scale_dpi(SIDEBAR_W, dpi) as u32).min(frame.width);
    if sw == 0 || frame.height == 0 {
        return;
    }
    let sep_color = if t.is_dark() {
        blend_over(t.sidebar_bg, [255, 255, 255, 22])
    } else {
        [223, 223, 228, 255]
    };
    let frost_tint = [
        t.sidebar_bg[0],
        t.sidebar_bg[1],
        t.sidebar_bg[2],
        SIDEBAR_FROST_ALPHA,
    ];
    let active_backdrop = if window_active {
        backdrop.filter(|b| b.width == sw && b.height == frame.height)
    } else {
        None
    };

    let w = frame.width as usize;
    let swu = sw as usize;
    for y in 0..frame.height as usize {
        let row = y * w;
        let bd_row = y * swu;
        for x in 0..swu {
            let color = if x + 1 == swu {
                sep_color
            } else if let Some(bd) = active_backdrop {
                let p = (bd_row + x) * 4;
                let bg = [bd.rgba[p], bd.rgba[p + 1], bd.rgba[p + 2], 255];
                blend_over(bg, frost_tint)
            } else {
                t.sidebar_bg
            };
            frame.rgba[(row + x) * 4..][..4].copy_from_slice(&color);
        }
    }

    let Some(mut cv) = Canvas::new_pixels(sw, frame.height, scale) else {
        return;
    };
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
    if overlay.width == sw && overlay.height == frame.height {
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

/// 在已贴图的父窗 `HDC` 上叠加侧边栏 5 项 ClearType 中文标题。
pub(super) unsafe fn draw_sidebar_labels(hdc: HDC, dpi: i32, fonts: FontHandles, active: usize) {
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
