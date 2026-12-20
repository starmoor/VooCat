//! 设置面板左侧 macOS Sequoia 导航边栏：5 分类胶囊绘制、命中测试与 ClearType 文字叠加。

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

pub(super) const SIDEBAR_W: i32 = 136;
const ITEM_X: i32 = 10;
const ITEM_W: i32 = 116;
const ITEM_H: i32 = 30;
const ITEM_TOP_Y: i32 = 18;
const ITEM_STEP_Y: i32 = 34;
const ITEM_PAD_X: i32 = 10;
const ITEM_RADIUS: f32 = 6.0;

pub(super) const PAGE_COUNT: usize = 5;
pub(super) const PAGE_TITLES: [&str; PAGE_COUNT] = [
    "陪伴与行为",
    "外观与天气",
    "声音与白噪音",
    "对话与 Mod",
    "高级与数据",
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

/// 将侧边栏底色、1px 竖分隔线与选中/悬停圆角胶囊绘制到整窗背景帧上。
pub(super) fn paint_sidebar_bg(
    frame: &mut Frame,
    dpi: i32,
    t: &Theme,
    active: usize,
    hovered: Option<usize>,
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
    let w = frame.width as usize;
    for y in 0..frame.height as usize {
        let row = y * w;
        for x in 0..sw as usize {
            let color = if x + 1 == sw as usize {
                sep_color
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
            let dst = y * sw as usize * 4;
            let src = y * w * 4;
            slice.rgba[dst..dst + sw as usize * 4]
                .copy_from_slice(&frame.rgba[src..src + sw as usize * 4]);
        }
        composite_premul_over(&mut slice, &overlay);
        for y in 0..frame.height as usize {
            let src = y * sw as usize * 4;
            let dst = y * w * 4;
            frame.rgba[dst..dst + sw as usize * 4]
                .copy_from_slice(&slice.rgba[src..src + sw as usize * 4]);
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
