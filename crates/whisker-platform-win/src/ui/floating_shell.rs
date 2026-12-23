//! 共享无边框圆角毛玻璃浮窗壳：去除粗标题栏、Win11 DWM Acrylic 实时磨砂（Win10 圆角纯色回退）、顶部拖拽与右上角自绘关闭按钮。

use whisker_render::{
    canvas::Canvas,
    frame::Frame,
    ui::{
        PanelSurface, Theme, UiRect,
        controls::{render_panel_bg, render_panel_bg_acrylic},
        primitives::{draw_rounded_fill, draw_rounded_stroke},
    },
};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, POINT, RECT};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateRoundRectRgn, DeleteObject, EndPaint, HGDIOBJ, PAINTSTRUCT, ScreenToClient,
    SetWindowRgn,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent};
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GetClientRect, HTCAPTION, HTCLIENT, LWA_ALPHA, SetLayeredWindowAttributes,
    SetWindowLongPtrW, WINDOW_EX_STYLE, WINDOW_STYLE, WS_CLIPCHILDREN, WS_EX_LAYERED,
    WS_EX_TOPMOST, WS_POPUP,
};

use super::{
    CompositedLabel, apply_window_chrome, blit_frame, dpi_scale, invalidate_logical,
    paint_composited_frame, scale_dpi, theme, widgets::composite_premul_over,
};

/// 浮窗壳标准窗口样式：无系统粗标题栏、保留子控件裁切。
pub(crate) const SHELL_STYLE: WINDOW_STYLE = WINDOW_STYLE(WS_POPUP.0 | WS_CLIPCHILDREN.0);
/// 浮窗壳默认置顶扩展样式。
pub(crate) const SHELL_EX_STYLE: WINDOW_EX_STYLE = WINDOW_EX_STYLE(WS_EX_TOPMOST.0);
/// 顶部自绘标题栏逻辑高度（供拖动、标题与关闭按钮共享）。
pub(crate) const SHELL_HEADER_H: i32 = 38;
/// 非 Win11 回退模式的轻度半透明不透明度（246 / 255 ≈ 96.5%）。
const FALLBACK_ALPHA: u8 = 246;
/// 回退圆角裁剪逻辑半径（与 Sequoia 窗口圆角保持一致）。
const FALLBACK_RADIUS: i32 = 12;

/// 浮窗顶部关闭按钮逻辑矩形（尺寸 `24×24`，距右缘 `12px`、顶缘 `7px`）。
pub(crate) const fn close_button_rect(client_w: i32) -> (i32, i32, i32, i32) {
    (client_w - 36, 7, 24, 24)
}

/// 浮窗标题逻辑矩形（留出左侧 `16px` 与右侧关闭按钮避让区）。
pub(crate) const fn title_rect(client_w: i32) -> (i32, i32, i32, i32) {
    let w = if client_w > 60 { client_w - 60 } else { 0 };
    (16, 7, w, 24)
}

/// 浮窗非内容区命中测试结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ShellHit {
    Close,
    Drag,
    Client,
}

/// 按客户区物理坐标判定命中关闭按钮、顶部拖拽区或正文区。
pub(crate) fn hit_test(client_w: i32, dpi: i32, px: i32, py: i32) -> ShellHit {
    let (cx, cy, cw, ch) = close_button_rect(client_w);
    let cx0 = scale_dpi(cx, dpi);
    let cy0 = scale_dpi(cy, dpi);
    let cx1 = scale_dpi(cx + cw, dpi);
    let cy1 = scale_dpi(cy + ch, dpi);
    if px >= cx0 && px < cx1 && py >= cy0 && py < cy1 {
        return ShellHit::Close;
    }
    if py >= 0 && py < scale_dpi(SHELL_HEADER_H, dpi) {
        return ShellHit::Drag;
    }
    ShellHit::Client
}

/// 将 `WM_NCHITTEST` 的屏幕坐标转换为浮窗命中结果（`HTCAPTION` 或 `HTCLIENT`）。
pub(crate) unsafe fn handle_nchittest(
    hwnd: HWND,
    client_w: i32,
    dpi: i32,
    lparam: LPARAM,
) -> isize {
    let mut pt = POINT {
        x: (lparam.0 & 0xFFFF) as i16 as i32,
        y: ((lparam.0 >> 16) & 0xFFFF) as i16 as i32,
    };
    if unsafe { ScreenToClient(hwnd, &mut pt).as_bool() }
        && hit_test(client_w, dpi, pt.x, pt.y) == ShellHit::Drag
    {
        return HTCAPTION as isize;
    }
    HTCLIENT as isize
}

/// 判断 `WM_LBUTTONDOWN` 的客户区物理坐标是否点击右上角关闭按钮。
pub(crate) fn is_close_click(client_w: i32, dpi: i32, lparam: LPARAM) -> bool {
    let px = (lparam.0 & 0xFFFF) as i16 as i32;
    let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
    hit_test(client_w, dpi, px, py) == ShellHit::Close
}

/// 在 `WM_MOUSEMOVE` 中更新关闭按钮悬停态，并在进入悬停时注册 `WM_MOUSELEAVE`。
pub(crate) unsafe fn track_close_hover(
    hwnd: HWND,
    client_w: i32,
    dpi: i32,
    lparam: LPARAM,
    hovered: &mut bool,
) -> bool {
    let px = (lparam.0 & 0xFFFF) as i16 as i32;
    let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
    let next = hit_test(client_w, dpi, px, py) == ShellHit::Close;
    if *hovered == next {
        return false;
    }
    *hovered = next;
    if next {
        let mut tme = TRACKMOUSEEVENT {
            cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
            dwFlags: TME_LEAVE,
            hwndTrack: hwnd,
            dwHoverTime: 0,
        };
        unsafe {
            let _ = TrackMouseEvent(&mut tme);
        }
    }
    let (cx, cy, cw, ch) = close_button_rect(client_w);
    unsafe { invalidate_logical(hwnd, dpi, cx - 2, cy - 2, cw + 4, ch + 4) };
    true
}

/// 在 `WM_MOUSELEAVE` 中清除关闭按钮悬停态。
pub(crate) unsafe fn clear_close_hover(hwnd: HWND, client_w: i32, dpi: i32, hovered: &mut bool) {
    if !*hovered {
        return;
    }
    *hovered = false;
    let (cx, cy, cw, ch) = close_button_rect(client_w);
    unsafe { invalidate_logical(hwnd, dpi, cx - 2, cy - 2, cw + 4, ch + 4) };
}

/// 为无边框浮窗应用 Win11 原生 DWM Acrylic + 圆角；不支持的系统回退为圆角区域裁剪 + 轻微半透明纯色底板。
/// 返回 `true` 表示已成功启用实时 DWM Acrylic。
pub(crate) unsafe fn apply_shell_chrome(
    hwnd: HWND,
    client_w: i32,
    client_h: i32,
    dpi: i32,
) -> bool {
    if hwnd.is_invalid() {
        return false;
    }
    if theme::apply_window_acrylic(hwnd) {
        // 清理可能存在的旧回退区域裁剪，让 DWM 原生抗锯齿圆角生效。
        unsafe {
            let _ = SetWindowRgn(hwnd, None, true);
        }
        return true;
    }
    unsafe {
        let _ = SetWindowLongPtrW(
            hwnd,
            GWL_EXSTYLE,
            (SHELL_EX_STYLE.0 | WS_EX_LAYERED.0) as isize,
        );
        let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), FALLBACK_ALPHA, LWA_ALPHA);
        let pw = scale_dpi(client_w, dpi);
        let ph = scale_dpi(client_h, dpi);
        let r = scale_dpi(FALLBACK_RADIUS, dpi) * 2;
        let rgn = CreateRoundRectRgn(0, 0, pw + 1, ph + 1, r, r);
        if !rgn.is_invalid() && SetWindowRgn(hwnd, Some(rgn), true) == 0 {
            let _ = DeleteObject(HGDIOBJ(rgn.0));
        }
    }
    apply_window_chrome(hwnd);
    false
}

/// 绘制浮窗背景帧、顶部极简关闭按钮与可选 ClearType 标题/标签集合。
#[allow(clippy::too_many_arguments)]
pub(crate) unsafe fn paint_shell_frame(
    hwnd: HWND,
    dpi: i32,
    client_w: i32,
    acrylic: bool,
    close_hovered: bool,
    surface: &PanelSurface<'_>,
    labels: &[CompositedLabel<'_>],
) {
    unsafe {
        paint_shell_frame_with(
            hwnd,
            dpi,
            client_w,
            acrylic,
            close_hovered,
            surface,
            labels,
            |_, _, _| {},
        );
    }
}

/// 绘制浮窗背景帧、可选前景叠加层、顶部极简关闭按钮与可选 ClearType 标题/标签集合。
#[allow(clippy::too_many_arguments)]
pub(crate) unsafe fn paint_shell_frame_with(
    hwnd: HWND,
    dpi: i32,
    client_w: i32,
    acrylic: bool,
    close_hovered: bool,
    surface: &PanelSurface<'_>,
    labels: &[CompositedLabel<'_>],
    overlay: impl FnOnce(&mut Frame, f32, &Theme),
) {
    unsafe {
        paint_frame_impl(
            hwnd,
            dpi,
            client_w,
            acrylic,
            Some(close_hovered),
            None,
            surface,
            labels,
            overlay,
        );
    }
}

/// 绘制无关闭按钮的极简毛玻璃浮卡帧（支持在 Win11 Acrylic 上叠加主题色晕，适用于托盘悬停状态卡等纯展示浮层）。
#[allow(clippy::too_many_arguments)]
pub(crate) unsafe fn paint_popover_frame_with(
    hwnd: HWND,
    dpi: i32,
    client_w: i32,
    acrylic: bool,
    acrylic_tint: [u8; 4],
    surface: &PanelSurface<'_>,
    labels: &[CompositedLabel<'_>],
    overlay: impl FnOnce(&mut Frame, f32, &Theme),
) {
    unsafe {
        paint_frame_impl(
            hwnd,
            dpi,
            client_w,
            acrylic,
            None,
            Some(acrylic_tint),
            surface,
            labels,
            overlay,
        );
    }
}

#[allow(clippy::too_many_arguments)]
unsafe fn paint_frame_impl(
    hwnd: HWND,
    dpi: i32,
    client_w: i32,
    acrylic: bool,
    close_hovered: Option<bool>,
    acrylic_tint: Option<[u8; 4]>,
    surface: &PanelSurface<'_>,
    labels: &[CompositedLabel<'_>],
    overlay: impl FnOnce(&mut Frame, f32, &Theme),
) {
    let mut ps = PAINTSTRUCT::default();
    let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
    let mut rc = RECT::default();
    if !hdc.is_invalid() && unsafe { GetClientRect(hwnd, &mut rc).is_ok() } {
        let pw = rc.right.saturating_sub(rc.left).max(0) as u32;
        let ph = rc.bottom.saturating_sub(rc.top).max(0) as u32;
        let scale = dpi_scale(dpi);
        let t = theme::current();
        let rendered = if acrylic {
            render_panel_bg_acrylic(pw, ph, scale, t, surface)
        } else {
            render_panel_bg(pw, ph, scale, t, surface)
        };
        if let Some(mut frame) = rendered {
            if acrylic && let Some(tint) = acrylic_tint {
                fill_acrylic_tint(&mut frame, scale, tint);
            }
            overlay(&mut frame, scale, t);
            if let Some(hovered) = close_hovered {
                overlay_close_button(&mut frame, client_w, scale, t, hovered, !acrylic);
            } else if !acrylic {
                overlay_fallback_border(&mut frame, scale, t);
            }
            if !unsafe { paint_composited_frame(hwnd, hdc, &frame, labels) } {
                unsafe { blit_frame(hdc, 0, 0, &frame) };
            }
        }
    }
    unsafe {
        let _ = EndPaint(hwnd, &ps);
    }
}

fn fill_acrylic_tint(frame: &mut Frame, scale: f32, tint: [u8; 4]) {
    let Some(mut cv) = Canvas::new_pixels(frame.width, frame.height, scale) else {
        return;
    };
    let w = frame.width as f32 / scale;
    let h = frame.height as f32 / scale;
    draw_rounded_fill(&mut cv, UiRect::new(0.0, 0.0, w, h), 0.0, tint);
    let mut tinted = cv.into_frame();
    composite_premul_over(&mut tinted, frame);
    *frame = tinted;
}

fn overlay_fallback_border(frame: &mut Frame, scale: f32, t: &Theme) {
    let Some(mut cv) = Canvas::new_pixels(frame.width, frame.height, scale) else {
        return;
    };
    let w = frame.width as f32 / scale;
    let h = frame.height as f32 / scale;
    draw_rounded_stroke(
        &mut cv,
        UiRect::new(0.5, 0.5, (w - 1.0).max(0.0), (h - 1.0).max(0.0)),
        FALLBACK_RADIUS as f32,
        1.0,
        t.card_border,
    );
    let overlay = cv.into_frame();
    composite_premul_over(frame, &overlay);
}

fn overlay_close_button(
    frame: &mut Frame,
    client_w: i32,
    scale: f32,
    t: &Theme,
    hovered: bool,
    draw_outer_border: bool,
) {
    let Some(mut cv) = Canvas::new_pixels(frame.width, frame.height, scale) else {
        return;
    };
    if draw_outer_border {
        let w = frame.width as f32 / scale;
        let h = frame.height as f32 / scale;
        draw_rounded_stroke(
            &mut cv,
            UiRect::new(0.5, 0.5, (w - 1.0).max(0.0), (h - 1.0).max(0.0)),
            FALLBACK_RADIUS as f32,
            1.0,
            t.card_border,
        );
    }
    let (cx, cy, cw, ch) = close_button_rect(client_w);
    if hovered {
        let bg = if t.is_dark() {
            [255, 255, 255, 34]
        } else {
            [0, 0, 0, 20]
        };
        draw_rounded_fill(
            &mut cv,
            UiRect::new(cx as f32, cy as f32, cw as f32, ch as f32),
            6.0,
            bg,
        );
    }
    let stroke = if hovered {
        t.text_primary
    } else {
        t.text_secondary
    };
    let mut overlay = cv.into_frame();
    draw_close_glyph_aa(
        &mut overlay,
        scale,
        cx as f32 + cw as f32 * 0.5,
        cy as f32 + ch as f32 * 0.5,
        4.5,
        1.45,
        stroke,
    );
    composite_premul_over(frame, &overlay);
}

/// 在预乘 RGBA 帧上以有符号距离场（SDF）绘制抗锯齿 `×` 图标，避免引入额外绘图依赖。
fn draw_close_glyph_aa(
    frame: &mut Frame,
    scale: f32,
    cx: f32,
    cy: f32,
    half: f32,
    stroke_w: f32,
    color: [u8; 4],
) {
    let half_w = stroke_w * 0.5;
    let pad = half + half_w + 1.5;
    let x0 = ((cx - pad) * scale).floor().max(0.0) as u32;
    let y0 = ((cy - pad) * scale).floor().max(0.0) as u32;
    let x1 = ((cx + pad) * scale).ceil().min(frame.width as f32) as u32;
    let y1 = ((cy + pad) * scale).ceil().min(frame.height as f32) as u32;
    let fw = frame.width as usize;
    let aa = 0.75 / scale.max(0.5);

    for py in y0..y1 {
        let ly = (py as f32 + 0.5) / scale;
        for px in x0..x1 {
            let lx = (px as f32 + 0.5) / scale;
            let d1 = dist_to_segment(lx, ly, cx - half, cy - half, cx + half, cy + half);
            let d2 = dist_to_segment(lx, ly, cx + half, cy - half, cx - half, cy + half);
            let d = d1.min(d2);
            let cov = ((half_w + aa - d) / (2.0 * aa)).clamp(0.0, 1.0);
            if cov <= 0.0 {
                continue;
            }
            let sa = (color[3] as f32 / 255.0) * cov;
            let p = (py as usize * fw + px as usize) * 4;
            let inv = 1.0 - sa;
            for (c, &ch) in color.iter().enumerate().take(3) {
                let src = ch as f32 * sa;
                let dst = frame.rgba[p + c] as f32;
                frame.rgba[p + c] = (src + dst * inv).round().clamp(0.0, 255.0) as u8;
            }
            let out_a = sa * 255.0 + frame.rgba[p + 3] as f32 * inv;
            frame.rgba[p + 3] = out_a.round().clamp(0.0, 255.0) as u8;
        }
    }
}

fn dist_to_segment(px: f32, py: f32, x0: f32, y0: f32, x1: f32, y1: f32) -> f32 {
    let vx = x1 - x0;
    let vy = y1 - y0;
    let len_sq = vx * vx + vy * vy;
    let t = if len_sq > 0.0 {
        (((px - x0) * vx + (py - y0) * vy) / len_sq).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let dx = px - (x0 + t * vx);
    let dy = py - (y0 + t * vy);
    (dx * dx + dy * dy).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shell_hit_test_distinguishes_close_drag_and_client() {
        let cw = 380;
        let dpi = 96;
        let (cx, cy, w, h) = close_button_rect(cw);
        assert_eq!(hit_test(cw, dpi, cx + w / 2, cy + h / 2), ShellHit::Close);
        assert_eq!(hit_test(cw, dpi, 24, 16), ShellHit::Drag);
        assert_eq!(hit_test(cw, dpi, 24, SHELL_HEADER_H + 10), ShellHit::Client);
        // 150% DPI 缩放验证
        let dpi150 = 144;
        assert_eq!(
            hit_test(
                cw,
                dpi150,
                scale_dpi(cx + 2, dpi150),
                scale_dpi(cy + 2, dpi150)
            ),
            ShellHit::Close
        );
        assert_eq!(
            hit_test(cw, dpi150, 10, scale_dpi(SHELL_HEADER_H, dpi150)),
            ShellHit::Client
        );
    }
}
