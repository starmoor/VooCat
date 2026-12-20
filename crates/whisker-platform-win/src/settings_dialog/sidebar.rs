//! 设置面板左侧 macOS Sequoia 导航边栏：6 分类胶囊绘制（选中态高斯模糊 + 80% 半透明毛玻璃）、命中测试与 ClearType 文字叠加。

use whisker_render::{
    canvas::Canvas,
    frame::Frame,
    ui::{
        Theme, UiRect, colorref,
        menu::blur_backdrop,
        primitives::{draw_rounded_fill, draw_rounded_stroke},
    },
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
/// 选中胶囊半透明度 80%（`0.80 * 255 = 204`），透出 20% 高斯模糊背板并保证白字清晰可读。
const ACTIVE_GLASS_ALPHA: u8 = 204;

pub(super) const PAGE_COUNT: usize = 6;
pub(super) const PAGE_TITLES: [&str; PAGE_COUNT] = [
    "陪伴与行为",
    "定时提醒",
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

/// 将侧边栏底色、1px 竖分隔线、选中态高斯模糊 80% 半透明胶囊与悬停胶囊绘制到整窗背景帧上。
pub(super) fn paint_sidebar_bg(
    frame: &mut Frame,
    dpi: i32,
    t: &Theme,
    active: usize,
    hovered: Option<usize>,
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

    let mut slice = Frame::empty(sw, frame.height);
    for y in 0..frame.height as usize {
        let dst = y * swu * 4;
        let src = y * w * 4;
        slice.rgba[dst..dst + swu * 4].copy_from_slice(&frame.rgba[src..src + swu * 4]);
    }

    // 1. 悬停态轻底色胶囊。
    if let Some(hi) = hovered.filter(|&i| i != active && i < PAGE_COUNT)
        && let Some(mut cv) = Canvas::new_pixels(sw, frame.height, scale)
    {
        let hover_color = if t.is_dark() {
            [255, 255, 255, 18]
        } else {
            [0, 0, 0, 14]
        };
        let y = (ITEM_TOP_Y + (hi as i32) * ITEM_STEP_Y) as f32;
        draw_rounded_fill(
            &mut cv,
            UiRect::new(ITEM_X as f32, y, ITEM_W as f32, ITEM_H as f32),
            ITEM_RADIUS,
            hover_color,
        );
        let overlay = cv.into_frame();
        if overlay.width == sw && overlay.height == frame.height {
            composite_premul_over(&mut slice, &overlay);
        }
    }

    // 2. 选中态：柔和外圈高斯模糊光晕 + 胶囊内 80% 半透明毛玻璃叠加（透出高斯模糊背板）+ 1px 玻璃高光描边。
    if active < PAGE_COUNT {
        paint_active_frosted_pill(&mut slice, dpi, scale, t, active, backdrop);
    }

    for y in 0..frame.height as usize {
        let src = y * swu * 4;
        let dst = y * w * 4;
        frame.rgba[dst..dst + swu * 4].copy_from_slice(&slice.rgba[src..src + swu * 4]);
    }
}

/// 绘制选中项的高斯模糊半透明胶囊：外圈柔和模糊辉光 + 80% 半透明强调色覆于高斯模糊背板之上。
fn paint_active_frosted_pill(
    slice: &mut Frame,
    dpi: i32,
    scale: f32,
    t: &Theme,
    active: usize,
    backdrop: Option<&Frame>,
) {
    let (sw, sh) = (slice.width, slice.height);
    let y_logical = (ITEM_TOP_Y + (active as i32) * ITEM_STEP_Y) as f32;
    let rect = UiRect::new(ITEM_X as f32, y_logical, ITEM_W as f32, ITEM_H as f32);

    // 局部小块渲染柔和外圈高斯模糊光晕（仅覆盖选中项上下邻域，耗时 < 0.5ms）。
    let pad = 10;
    let py0 = (scale_dpi(ITEM_TOP_Y + (active as i32) * ITEM_STEP_Y - pad, dpi)).max(0) as u32;
    let py1 = (scale_dpi(
        ITEM_TOP_Y + (active as i32) * ITEM_STEP_Y + ITEM_H + pad,
        dpi,
    ) as u32)
        .min(sh);
    let ph = py1.saturating_sub(py0);
    if ph > 0
        && let Some(mut glow_cv) = Canvas::new_pixels(sw, ph, scale)
    {
        let local_y = y_logical - (py0 as f32 / scale);
        draw_rounded_fill(
            &mut glow_cv,
            UiRect::new(ITEM_X as f32, local_y, ITEM_W as f32, ITEM_H as f32),
            ITEM_RADIUS,
            [t.accent[0], t.accent[1], t.accent[2], 120],
        );
        let raw_glow = glow_cv.into_frame();
        // 先合成在侧边栏底色上再做两趟高斯模糊，形成平滑柔和的磨砂外辉光。
        let mut glow_base = Frame::empty(sw, ph);
        for px in glow_base.rgba.chunks_exact_mut(4) {
            px.copy_from_slice(&t.sidebar_bg);
        }
        composite_premul_over(&mut glow_base, &raw_glow);
        let blurred_glow = blur_backdrop(&glow_base, scale * 0.7);
        let swu = sw as usize;
        for ly in 0..ph as usize {
            let sy = py0 as usize + ly;
            let dst_row = sy * swu * 4;
            let src_row = ly * swu * 4;
            for x in 0..swu.saturating_sub(1) {
                let d = dst_row + x * 4;
                let s = src_row + x * 4;
                // 柔和混入 55% 高斯辉光，保留侧边栏清爽底色。
                let g = [
                    blurred_glow.rgba[s],
                    blurred_glow.rgba[s + 1],
                    blurred_glow.rgba[s + 2],
                    140,
                ];
                let dst = [
                    slice.rgba[d],
                    slice.rgba[d + 1],
                    slice.rgba[d + 2],
                    slice.rgba[d + 3],
                ];
                slice.rgba[d..d + 4].copy_from_slice(&blend_over(dst, g));
            }
        }
    }

    // 生成圆角胶囊抗锯齿蒙版，在胶囊内按 80% 半透明叠加于高斯模糊背板之上。
    let Some(mut mask_cv) = Canvas::new_pixels(sw, sh, scale) else {
        return;
    };
    draw_rounded_fill(&mut mask_cv, rect, ITEM_RADIUS, [255, 255, 255, 255]);
    let mask = mask_cv.into_frame();
    if mask.width != sw || mask.height != sh {
        return;
    }
    let valid_backdrop = backdrop.filter(|b| b.width == sw && b.height == sh);
    let accent_80 = [t.accent[0], t.accent[1], t.accent[2], ACTIVE_GLASS_ALPHA];
    let swu = sw as usize;
    for y in 0..sh as usize {
        for x in 0..swu.saturating_sub(1) {
            let p = (y * swu + x) * 4;
            let cov = mask.rgba[p + 3];
            if cov == 0 {
                continue;
            }
            let bg = match valid_backdrop {
                Some(bd) => [bd.rgba[p], bd.rgba[p + 1], bd.rgba[p + 2], 255],
                None => [slice.rgba[p], slice.rgba[p + 1], slice.rgba[p + 2], 255],
            };
            let glass = blend_over(bg, accent_80);
            let dst = [slice.rgba[p], slice.rgba[p + 1], slice.rgba[p + 2], 255];
            let out = blend_over(dst, [glass[0], glass[1], glass[2], cov]);
            slice.rgba[p..p + 4].copy_from_slice(&out);
        }
    }

    // 1px 半透明毛玻璃高光描边，提升选中态层次感。
    if let Some(mut rim_cv) = Canvas::new_pixels(sw, sh, scale) {
        let rim = if t.is_dark() {
            [255, 255, 255, 68]
        } else {
            [255, 255, 255, 96]
        };
        draw_rounded_stroke(&mut rim_cv, rect, ITEM_RADIUS, 1.0, rim);
        let rim_frame = rim_cv.into_frame();
        if rim_frame.width == sw && rim_frame.height == sh {
            composite_premul_over(slice, &rim_frame);
        }
    }
}

/// 在已贴图的父窗 `HDC` 上叠加侧边栏 6 项 ClearType 中文标题。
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
