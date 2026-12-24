//! 自绘 `BS_OWNERDRAW` 控件绘制逻辑：负责背板切片合成、帧绘制与 ClearType 文本/链接下划线叠加。

use whisker_render::{
    frame::Frame,
    ui::{
        colorref,
        controls::{
            ControlState, ToggleAlign, button_text_color, render_button_frame,
            render_checkbox_frame, render_toggle_frame,
        },
    },
};
use windows::Win32::Foundation::{COLORREF, HWND, POINT, RECT};
use windows::Win32::Graphics::Gdi::{
    CreateSolidBrush, DT_CALCRECT, DT_CENTER, DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_SINGLELINE,
    DT_VCENTER, DeleteObject, DrawTextW, FillRect, HFONT, HGDIOBJ, ScreenToClient, SelectObject,
    SetBkMode, SetTextColor, TRANSPARENT,
};
use windows::Win32::UI::Controls::{
    DRAWITEMSTRUCT, ODS_DISABLED, ODS_FOCUS, ODS_NOFOCUSRECT, ODS_SELECTED,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GWLP_USERDATA, GetWindowLongPtrW, GetWindowRect, SendMessageW, WM_GETFONT,
};

use super::cartoon::{CARTOON_INK, render_cartoon_button_frame};
use super::{CtrlVisual, WidgetKind};
use crate::ui::{
    CompositedLabel, SurfaceRole, blit_frame, dpi_scale, paint_composited_frame, scale_dpi, theme,
};

/// 将预乘 RGBA 源帧按 Porter-Duff source-over 合成到不透明磨砂背板切片上。
pub(crate) fn composite_premul_over(dst: &mut Frame, src: &Frame) {
    if dst.width != src.width || dst.height != src.height {
        return;
    }
    for (d, s) in dst.rgba.chunks_exact_mut(4).zip(src.rgba.chunks_exact(4)) {
        match s[3] {
            0 => continue,
            255 => d.copy_from_slice(s),
            a => {
                let inv = (255 - a) as u16;
                for c in 0..3 {
                    d[c] = (s[c] as u16 + (d[c] as u16 * inv + 127) / 255).min(255) as u8;
                }
                d[3] = 255;
            }
        }
    }
}

/// 从父窗 80% 磨砂整窗帧中按子控件客户区位置切出精确背板切片。
pub(crate) unsafe fn slice_backdrop(
    parent: HWND,
    child: HWND,
    frame: &Frame,
    pw: u32,
    ph: u32,
) -> Option<Frame> {
    if parent.is_invalid() || pw == 0 || ph == 0 {
        return None;
    }
    let mut wr = RECT::default();
    unsafe { GetWindowRect(child, &mut wr).ok()? };
    let mut pt = POINT {
        x: wr.left,
        y: wr.top,
    };
    unsafe { ScreenToClient(parent, &mut pt).as_bool() }.then_some(())?;
    let mut slice = Frame::empty(pw, ph);
    for row in 0..ph {
        let sy = pt.y.saturating_add(row as i32);
        if sy < 0 || sy as u32 >= frame.height {
            continue;
        }
        let (sr, dr) = (
            sy as usize * frame.width as usize,
            row as usize * pw as usize,
        );
        for col in 0..pw {
            let sx = pt.x.saturating_add(col as i32);
            if sx >= 0 && (sx as u32) < frame.width {
                slice.rgba[(dr + col as usize) * 4..][..4]
                    .copy_from_slice(&frame.rgba[(sr + sx as usize) * 4..][..4]);
            }
        }
    }
    Some(slice)
}

/// 在父窗口 `WM_DRAWITEM` 中绘制自绘控件，并为毛玻璃控件透明叠加父窗磨砂背板切片。
pub(crate) unsafe fn draw_owner_item_with_backdrop(
    dis: &DRAWITEMSTRUCT,
    dpi: i32,
    parent: HWND,
    parent_frame: Option<&Frame>,
) -> bool {
    let raw = unsafe { GetWindowLongPtrW(dis.hwndItem, GWLP_USERDATA) };
    if raw == 0 {
        return false;
    }
    // SAFETY: 句柄尚未收到 `WM_NCDESTROY`，且绘制与销毁均在同 UI 线程串行执行。
    let vis = unsafe { &*(raw as *const CtrlVisual) };
    let (kind, hovered, pressed, checked) = (vis.kind, vis.hovered, vis.pressed, vis.checked);
    let disabled = (dis.itemState.0 & ODS_DISABLED.0) != 0;
    let focused =
        (dis.itemState.0 & ODS_FOCUS.0) != 0 && (dis.itemState.0 & ODS_NOFOCUSRECT.0) == 0;
    let state = ControlState {
        hovered,
        pressed: pressed || (dis.itemState.0 & ODS_SELECTED.0) != 0,
        focused,
        disabled,
        checked,
    };
    let pw = dis.rcItem.right.saturating_sub(dis.rcItem.left).max(0) as u32;
    let ph = dis.rcItem.bottom.saturating_sub(dis.rcItem.top).max(0) as u32;
    if pw == 0 || ph == 0 {
        return true;
    }
    let (scale, t, mut text_rc, mut underline_link) =
        (dpi_scale(dpi), theme::current(), dis.rcItem, false);
    let center_fmt = DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS;
    let left_fmt = DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS;
    let text_fg = if state.disabled {
        t.text_disabled
    } else {
        t.text_primary
    };
    let (fg, fmt) = match kind {
        WidgetKind::Push { kind, bg } => {
            if let Some(f) = render_button_frame(pw, ph, scale, bg.color(t), t, kind, state) {
                unsafe { blit_frame(dis.hDC, dis.rcItem.left, dis.rcItem.top, &f) };
            }
            let pad = scale_dpi(6, dpi);
            (text_rc.left, text_rc.right) = (text_rc.left + pad, text_rc.right - pad);
            (button_text_color(t, kind, state), center_fmt)
        }
        WidgetKind::FrostedPush { kind } => {
            let frame = if let Some(pf) = parent_frame
                && let Some(mut s) = unsafe { slice_backdrop(parent, dis.hwndItem, pf, pw, ph) }
            {
                if let Some(b) = render_button_frame(pw, ph, scale, [0, 0, 0, 0], t, kind, state) {
                    composite_premul_over(&mut s, &b);
                }
                Some(s)
            } else {
                render_button_frame(pw, ph, scale, SurfaceRole::Window.color(t), t, kind, state)
            };
            if let Some(f) = frame {
                unsafe { blit_frame(dis.hDC, dis.rcItem.left, dis.rcItem.top, &f) };
            }
            let pad = scale_dpi(6, dpi);
            (text_rc.left, text_rc.right) = (text_rc.left + pad, text_rc.right - pad);
            (button_text_color(t, kind, state), center_fmt)
        }
        WidgetKind::Toggle { align, bg } => {
            if let Some(f) = render_toggle_frame(pw, ph, scale, bg.color(t), t, align, state) {
                unsafe { blit_frame(dis.hDC, dis.rcItem.left, dis.rcItem.top, &f) };
            }
            let gap = scale_dpi(42, dpi);
            match align {
                ToggleAlign::Left => text_rc.left += gap,
                ToggleAlign::Right => text_rc.right -= gap,
            }
            (text_fg, left_fmt)
        }
        WidgetKind::Checkbox { bg } => {
            if let Some(f) = render_checkbox_frame(pw, ph, scale, bg.color(t), t, state) {
                unsafe { blit_frame(dis.hDC, dis.rcItem.left, dis.rcItem.top, &f) };
            }
            text_rc.left += scale_dpi(21, dpi);
            (text_fg, left_fmt)
        }
        WidgetKind::Cartoon { primary, color_key } => {
            if let Some(f) = render_cartoon_button_frame(pw, ph, scale, color_key, primary, state) {
                unsafe { blit_frame(dis.hDC, dis.rcItem.left, dis.rcItem.top, &f) };
            }
            let pad = scale_dpi(6, dpi);
            text_rc.left += pad;
            text_rc.right -= pad;
            let shift = if state.pressed && !state.disabled {
                scale_dpi(1, dpi)
            } else {
                -scale_dpi(1, dpi)
            };
            text_rc.top += shift;
            text_rc.bottom += shift;
            (
                if state.disabled {
                    [134, 106, 90, 255]
                } else {
                    CARTOON_INK
                },
                center_fmt,
            )
        }
        WidgetKind::Link { bg } => {
            if let Some(role) = bg {
                let brush = unsafe { CreateSolidBrush(COLORREF(colorref(role.color(t)))) };
                if !brush.is_invalid() {
                    unsafe {
                        let _ = FillRect(dis.hDC, &dis.rcItem, brush);
                        let _ = DeleteObject(HGDIOBJ(brush.0));
                    }
                }
            } else if let Some(pf) = parent_frame
                && let Some(slice) = unsafe { slice_backdrop(parent, dis.hwndItem, pf, pw, ph) }
            {
                unsafe { blit_frame(dis.hDC, dis.rcItem.left, dis.rcItem.top, &slice) };
            }
            underline_link = state.hovered && !state.disabled;
            let color = match (state.disabled, state.pressed, state.hovered) {
                (true, _, _) => t.text_disabled,
                (_, true, _) => t.accent_pressed,
                (_, _, true) => t.accent_hover,
                _ => t.accent,
            };
            (color, left_fmt)
        }
    };

    let text = unsafe { crate::window_text(dis.hwndItem) };
    if !text.is_empty() && text_rc.right > text_rc.left {
        let mut wide: Vec<u16> = text.encode_utf16().collect();
        let font = HFONT(unsafe { SendMessageW(dis.hwndItem, WM_GETFONT, None, None).0 } as *mut _);
        let old_font = if !font.is_invalid() {
            unsafe { SelectObject(dis.hDC, HGDIOBJ(font.0)) }
        } else {
            HGDIOBJ::default()
        };
        unsafe {
            SetBkMode(dis.hDC, TRANSPARENT);
            SetTextColor(dis.hDC, COLORREF(colorref(fg)));
            let _ = DrawTextW(dis.hDC, &mut wide, &mut text_rc, fmt);
            if underline_link {
                let mut meas = text_rc;
                let _ = DrawTextW(
                    dis.hDC,
                    &mut wide,
                    &mut meas,
                    DT_LEFT | DT_SINGLELINE | DT_NOPREFIX | DT_CALCRECT,
                );
                let text_h = meas.bottom.saturating_sub(meas.top).max(1);
                let line_y = text_rc.top
                    + (text_rc.bottom.saturating_sub(text_rc.top) + text_h) / 2
                    + scale_dpi(1, dpi);
                let line_rc = RECT {
                    left: text_rc.left,
                    top: line_y,
                    right: meas.right.min(text_rc.right),
                    bottom: line_y + scale_dpi(1, dpi).max(1),
                };
                let br = CreateSolidBrush(COLORREF(colorref(fg)));
                if !br.is_invalid() {
                    let _ = FillRect(dis.hDC, &line_rc, br);
                    let _ = DeleteObject(HGDIOBJ(br.0));
                }
            }
            if !old_font.is_invalid() {
                SelectObject(dis.hDC, old_font);
            }
        }
    }
    true
}

/// 在 Win11 DWM Acrylic 表面上绘制自绘按钮或链接：透明外角透出实时毛玻璃，
/// 文字通过 `DrawThemeTextEx(DTT_COMPOSITED)` 写入完整 Alpha，避免发虚或消失。
pub(crate) unsafe fn draw_owner_item_acrylic(dis: &DRAWITEMSTRUCT, dpi: i32, parent: HWND) -> bool {
    let raw = unsafe { GetWindowLongPtrW(dis.hwndItem, GWLP_USERDATA) };
    if raw == 0 {
        return false;
    }
    let vis = unsafe { &*(raw as *const CtrlVisual) };
    let (kind, hovered, pressed, checked) = (vis.kind, vis.hovered, vis.pressed, vis.checked);
    let disabled = (dis.itemState.0 & ODS_DISABLED.0) != 0;
    let focused =
        (dis.itemState.0 & ODS_FOCUS.0) != 0 && (dis.itemState.0 & ODS_NOFOCUSRECT.0) == 0;
    let state = ControlState {
        hovered,
        pressed: pressed || (dis.itemState.0 & ODS_SELECTED.0) != 0,
        focused,
        disabled,
        checked,
    };
    let pw = dis.rcItem.right.saturating_sub(dis.rcItem.left).max(0) as u32;
    let ph = dis.rcItem.bottom.saturating_sub(dis.rcItem.top).max(0) as u32;
    if pw == 0 || ph == 0 {
        return true;
    }
    let (scale, t) = (dpi_scale(dpi), theme::current());
    let mut text_rc = RECT {
        left: 0,
        top: 0,
        right: pw as i32,
        bottom: ph as i32,
    };
    let center_fmt = (DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS).0;
    let left_fmt = (DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS).0;
    let text_fg = if state.disabled {
        t.text_disabled
    } else {
        t.text_primary
    };
    let (frame, fg, fmt) = match kind {
        WidgetKind::FrostedPush { kind } => {
            let Some(f) = render_button_frame(pw, ph, scale, [0, 0, 0, 0], t, kind, state) else {
                return false;
            };
            let pad = scale_dpi(6, dpi);
            text_rc.left += pad;
            text_rc.right = (text_rc.right - pad).max(text_rc.left);
            (f, button_text_color(t, kind, state), center_fmt)
        }
        WidgetKind::Push { kind, bg } => {
            let bg_rgba = match bg {
                SurfaceRole::Window => [0, 0, 0, 0],
                _ => bg.color(t),
            };
            let Some(f) = render_button_frame(pw, ph, scale, bg_rgba, t, kind, state) else {
                return false;
            };
            let pad = scale_dpi(6, dpi);
            text_rc.left += pad;
            text_rc.right = (text_rc.right - pad).max(text_rc.left);
            (f, button_text_color(t, kind, state), center_fmt)
        }
        WidgetKind::Toggle { align, bg } => {
            let Some(f) = render_toggle_frame(pw, ph, scale, bg.color(t), t, align, state) else {
                return false;
            };
            let gap = scale_dpi(42, dpi);
            match align {
                ToggleAlign::Left => text_rc.left = (text_rc.left + gap).min(text_rc.right),
                ToggleAlign::Right => text_rc.right = (text_rc.right - gap).max(text_rc.left),
            }
            (f, text_fg, left_fmt)
        }
        WidgetKind::Checkbox { bg } => {
            let Some(f) = render_checkbox_frame(pw, ph, scale, bg.color(t), t, state) else {
                return false;
            };
            text_rc.left = (text_rc.left + scale_dpi(21, dpi)).min(text_rc.right);
            (f, text_fg, left_fmt)
        }
        WidgetKind::Link { bg } => {
            let frame = match bg {
                None => Frame::empty(pw, ph),
                Some(role) => {
                    let mut solid = role.color(t);
                    solid[3] = 255;
                    let mut f = Frame::empty(pw, ph);
                    for px in f.rgba.chunks_exact_mut(4) {
                        px.copy_from_slice(&solid);
                    }
                    f
                }
            };
            let color = match (state.disabled, state.pressed, state.hovered) {
                (true, _, _) => t.text_disabled,
                (_, true, _) => t.accent_pressed,
                (_, _, true) => t.accent_hover,
                _ => t.accent,
            };
            (frame, color, left_fmt)
        }
        WidgetKind::Cartoon { .. } => {
            return unsafe { draw_owner_item_with_backdrop(dis, dpi, parent, None) };
        }
    };
    let text = unsafe { crate::window_text(dis.hwndItem) };
    let font = HFONT(unsafe { SendMessageW(dis.hwndItem, WM_GETFONT, None, None).0 } as *mut _);
    let label = CompositedLabel {
        rect: text_rc,
        font,
        color: fg,
        text: &text,
        flags: fmt,
    };
    let labels = if text.is_empty() || text_rc.right <= text_rc.left {
        &[][..]
    } else {
        std::slice::from_ref(&label)
    };
    if unsafe { paint_composited_frame(dis.hwndItem, dis.hDC, &frame, labels) } {
        return true;
    }
    unsafe { draw_owner_item_with_backdrop(dis, dpi, parent, None) }
}
