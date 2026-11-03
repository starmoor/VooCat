//! 自绘 `BS_OWNERDRAW` 控件子类化：将 Win32 按钮、开关、卡通贴纸按钮与纯文字链接渲染为对应风格并叠加 ClearType 文字。
//! 保持与原生 `BM_GETCHECK` / `BM_SETCHECK` / `BN_CLICKED` 与 `IsDialogMessageW` 键盘导航完全兼容。

use whisker_render::{
    canvas::Canvas,
    frame::Frame,
    ui::{
        UiRect, colorref,
        controls::{
            ButtonKind, ControlState, ToggleAlign, button_text_color, render_button_frame,
            render_checkbox_frame, render_toggle_frame,
        },
        primitives::{draw_rounded_fill, draw_rounded_stroke},
    },
};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateSolidBrush, DT_CALCRECT, DT_CENTER, DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_SINGLELINE,
    DT_VCENTER, DeleteObject, DrawTextW, FillRect, HFONT, HGDIOBJ, InvalidateRect, SelectObject,
    SetBkMode, SetTextColor, TRANSPARENT,
};
use windows::Win32::UI::Controls::{
    DRAWITEMSTRUCT, ODS_DISABLED, ODS_FOCUS, ODS_NOFOCUSRECT, ODS_SELECTED,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent, VK_SPACE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallWindowProcW, DefWindowProcW, GWLP_USERDATA, GWLP_WNDPROC, GetClientRect, GetWindowLongPtrW,
    IDC_HAND, LoadCursorW, SendMessageW, SetCursor, SetWindowLongPtrW, WM_CANCELMODE,
    WM_CAPTURECHANGED, WM_ENABLE, WM_ERASEBKGND, WM_GETFONT, WM_KEYDOWN, WM_KEYUP, WM_KILLFOCUS,
    WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_NCDESTROY, WM_SETCURSOR,
    WM_SETFOCUS, WM_SETFONT, WM_SETTEXT, WNDPROC,
};

use super::{SurfaceRole, WM_MOUSELEAVE_MSG, blit_frame, dpi_scale, scale_dpi, theme};

const BM_GETCHECK_MSG: u32 = 0x00F0;
const BM_SETCHECK_MSG: u32 = 0x00F1;
const CARTOON_INK: [u8; 4] = [74, 44, 29, 255];

/// 控件外观种类（语义底色在绘制时按当前主题解析，用于抗锯齿边缘融合）。
#[derive(Debug, Clone, Copy)]
pub(crate) enum WidgetKind {
    Push {
        kind: ButtonKind,
        bg: SurfaceRole,
    },
    Toggle {
        align: ToggleAlign,
        bg: SurfaceRole,
    },
    Checkbox {
        bg: SurfaceRole,
    },
    Cartoon {
        primary: bool,
        color_key: [u8; 4],
    },
    /// 纯文字蓝色链接；`bg = None` 时由父窗口先行贴入磨砂背板切片以透出 80% 模糊底。
    Link {
        bg: Option<SurfaceRole>,
    },
}

struct CtrlVisual {
    kind: WidgetKind,
    prev_proc: WNDPROC,
    hovered: bool,
    pressed: bool,
    checked: bool,
}

/// 渲染第三幕鱼形铭牌手绘卡通贴纸按钮：透明画布绘制后按 alpha 阈值硬切换色键，杜绝品红抗锯齿紫边。
fn render_cartoon_button_frame(
    pw: u32,
    ph: u32,
    scale: f32,
    color_key: [u8; 4],
    primary: bool,
    state: ControlState,
) -> Option<Frame> {
    let s = if scale.is_finite() && scale > 0.0 {
        scale.clamp(0.25, 16.0)
    } else {
        1.0
    };
    let mut cv = Canvas::new_pixels(pw, ph, s)?;
    let (w, h) = (pw as f32 / s, ph as f32 / s);
    let lip = 2.0;
    let press_dy = if state.pressed && !state.disabled {
        1.5
    } else {
        0.0
    };
    let body = UiRect::new(
        1.5,
        1.5 + press_dy,
        (w - 3.0).max(6.0),
        (h - 3.0 - lip).max(8.0),
    );
    let rad = (body.h * 0.44).min(11.0);
    let shadow = UiRect::new(body.x, body.y + (lip - press_dy).max(0.5), body.w, body.h);
    draw_rounded_fill(&mut cv, shadow, rad, CARTOON_INK);
    draw_rounded_stroke(&mut cv, shadow, rad, 2.0, CARTOON_INK);

    let fill = match (primary, state.disabled, state.pressed, state.hovered) {
        (true, true, _, _) => [226, 198, 146, 255],
        (true, false, true, _) => [231, 166, 51, 255],
        (true, false, false, true) => [255, 198, 92, 255],
        (true, false, false, false) => [246, 185, 72, 255],
        (false, true, _, _) => [236, 228, 212, 255],
        (false, false, true, _) => [245, 225, 184, 255],
        (false, false, false, true) => [255, 239, 206, 255],
        (false, false, false, false) => [255, 246, 226, 255],
    };
    draw_rounded_fill(&mut cv, body, rad, fill);
    if !state.disabled {
        let hi_inset = (rad * 0.55).max(5.0);
        if body.w > hi_inset * 2.0 + 4.0 {
            let hi = UiRect::new(
                body.x + hi_inset,
                body.y + 2.4,
                body.w - hi_inset * 2.0,
                2.0,
            );
            let hi_col = if primary {
                [255, 252, 240, 165]
            } else {
                [255, 255, 255, 190]
            };
            draw_rounded_fill(&mut cv, hi, 1.0, hi_col);
        }
    }
    draw_rounded_stroke(&mut cv, body, rad, 2.0, CARTOON_INK);

    let mut frame = cv.into_frame();
    for px in frame.rgba.chunks_exact_mut(4) {
        let a = px[3];
        if a < 128 {
            px.copy_from_slice(&color_key);
        } else if a < 255 {
            let inv = (255 - a) as u16;
            for c in 0..3 {
                px[c] = (px[c] as u16 + (CARTOON_INK[c] as u16 * inv) / 255).min(255) as u8;
            }
            px[3] = 255;
        }
    }
    Some(frame)
}

/// 为已创建的 `BS_OWNERDRAW` 按钮挂载自绘状态与悬停/点击子类过程（重复调用时原地更新，防泄漏与递归子类化）。
pub(crate) unsafe fn attach_widget(hwnd: HWND, kind: WidgetKind, checked: bool) {
    if hwnd.is_invalid() {
        return;
    }
    let target = widget_proc as *const () as isize;
    // SAFETY: 仅在同一 UI 线程操作已校验非空的 `hwnd`。
    unsafe {
        if GetWindowLongPtrW(hwnd, GWLP_WNDPROC) == target {
            let raw = GetWindowLongPtrW(hwnd, GWLP_USERDATA);
            if raw != 0 {
                let vis = &mut *(raw as *mut CtrlVisual);
                vis.kind = kind;
                vis.checked = checked;
                let _ = InvalidateRect(Some(hwnd), None, false);
                return;
            }
        }
        let state = Box::new(CtrlVisual {
            kind,
            prev_proc: None,
            hovered: false,
            pressed: false,
            checked,
        });
        let ptr = Box::into_raw(state);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, ptr as isize);
        let prev = SetWindowLongPtrW(hwnd, GWLP_WNDPROC, target);
        (*ptr).prev_proc = std::mem::transmute::<isize, WNDPROC>(prev);
    }
}

/// 在父窗口 `WM_DRAWITEM` 中绘制单个已挂载的 `BS_OWNERDRAW` 控件。
pub(crate) unsafe fn draw_owner_item(dis: &DRAWITEMSTRUCT, dpi: i32) -> bool {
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
    let scale = dpi_scale(dpi);
    let t = theme::current();
    let mut text_rc = dis.rcItem;
    let mut underline_link = false;
    let (fg, fmt) = match kind {
        WidgetKind::Push { kind, bg } => {
            let bg_rgba = bg.color(t);
            if let Some(frame) = render_button_frame(pw, ph, scale, bg_rgba, t, kind, state) {
                unsafe { blit_frame(dis.hDC, dis.rcItem.left, dis.rcItem.top, &frame) };
            }
            let pad = scale_dpi(6, dpi);
            text_rc.left += pad;
            text_rc.right -= pad;
            (
                button_text_color(t, kind, state),
                DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS,
            )
        }
        WidgetKind::Toggle { align, bg } => {
            let bg_rgba = bg.color(t);
            if let Some(frame) = render_toggle_frame(pw, ph, scale, bg_rgba, t, align, state) {
                unsafe { blit_frame(dis.hDC, dis.rcItem.left, dis.rcItem.top, &frame) };
            }
            let gap = scale_dpi(42, dpi);
            match align {
                ToggleAlign::Left => text_rc.left += gap,
                ToggleAlign::Right => text_rc.right -= gap,
            }
            let color = if state.disabled {
                t.text_disabled
            } else {
                t.text_primary
            };
            (
                color,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS,
            )
        }
        WidgetKind::Checkbox { bg } => {
            let bg_rgba = bg.color(t);
            if let Some(frame) = render_checkbox_frame(pw, ph, scale, bg_rgba, t, state) {
                unsafe { blit_frame(dis.hDC, dis.rcItem.left, dis.rcItem.top, &frame) };
            }
            text_rc.left += scale_dpi(21, dpi);
            let color = if state.disabled {
                t.text_disabled
            } else {
                t.text_primary
            };
            (
                color,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS,
            )
        }
        WidgetKind::Cartoon { primary, color_key } => {
            if let Some(frame) =
                render_cartoon_button_frame(pw, ph, scale, color_key, primary, state)
            {
                unsafe { blit_frame(dis.hDC, dis.rcItem.left, dis.rcItem.top, &frame) };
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
            let color = if state.disabled {
                [134, 106, 90, 255]
            } else {
                CARTOON_INK
            };
            (
                color,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS,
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
            }
            underline_link = state.hovered && !state.disabled;
            let color = if state.disabled {
                t.text_disabled
            } else if state.pressed {
                t.accent_pressed
            } else if state.hovered {
                t.accent_hover
            } else {
                t.accent
            };
            (
                color,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS,
            )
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

fn is_toggleable(kind: WidgetKind) -> bool {
    matches!(
        kind,
        WidgetKind::Toggle { .. } | WidgetKind::Checkbox { .. }
    )
}

fn point_inside_client(hwnd: HWND, lparam: LPARAM) -> bool {
    let x = (lparam.0 & 0xFFFF) as i16 as i32;
    let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
    let mut rc = RECT::default();
    if unsafe { GetClientRect(hwnd, &mut rc).is_err() } {
        return false;
    }
    x >= rc.left && x < rc.right && y >= rc.top && y < rc.bottom
}

unsafe fn call_prev(
    prev: WNDPROC,
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if prev.is_some() {
        unsafe { CallWindowProcW(prev, hwnd, msg, wparam, lparam) }
    } else {
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    }
}

unsafe extern "system" fn widget_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        // SAFETY: 同一 UI 线程且参数由 Win32 消息派发传入。
        unsafe { widget_proc_inner(hwnd, msg, wparam, lparam) }
    }))
    .unwrap_or(LRESULT(0))
}

unsafe fn widget_proc_inner(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let raw = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) };
    if raw == 0 {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    if msg == WM_NCDESTROY {
        unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0) };
        let boxed = unsafe { Box::from_raw(raw as *mut CtrlVisual) };
        return unsafe { call_prev(boxed.prev_proc, hwnd, msg, wparam, lparam) };
    }
    // SAFETY: 同一 UI 线程且在调用 `prev_proc` 前仅拷贝必要值或结束可变借用。
    let (prev, kind) = unsafe {
        let vis = &*(raw as *const CtrlVisual);
        (vis.prev_proc, vis.kind)
    };
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_SETCURSOR if matches!(kind, WidgetKind::Link { .. }) => {
            if let Ok(cur) = unsafe { LoadCursorW(None, IDC_HAND) } {
                unsafe {
                    SetCursor(Some(cur));
                }
                return LRESULT(1);
            }
            unsafe { call_prev(prev, hwnd, msg, wparam, lparam) }
        }
        BM_GETCHECK_MSG => {
            let checked = unsafe { (*(raw as *const CtrlVisual)).checked };
            LRESULT(if checked { 1 } else { 0 })
        }
        BM_SETCHECK_MSG => {
            unsafe {
                (*(raw as *mut CtrlVisual)).checked = wparam.0 != 0;
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let need_track = unsafe {
                let vis = &mut *(raw as *mut CtrlVisual);
                if !vis.hovered {
                    vis.hovered = true;
                    true
                } else {
                    false
                }
            };
            if need_track {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                unsafe {
                    let _ = TrackMouseEvent(&mut tme);
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
            }
            unsafe { call_prev(prev, hwnd, msg, wparam, lparam) }
        }
        WM_MOUSELEAVE_MSG => {
            unsafe {
                let vis = &mut *(raw as *mut CtrlVisual);
                vis.hovered = false;
                vis.pressed = false;
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            unsafe { call_prev(prev, hwnd, msg, wparam, lparam) }
        }
        WM_LBUTTONDBLCLK => {
            // `BUTTON` 默认带 `CS_DBLCLKS`，双击会吞掉第二次 `BN_CLICKED`，转为普通按下确保快速连点开关顺畅。
            unsafe { widget_proc(hwnd, WM_LBUTTONDOWN, wparam, lparam) }
        }
        WM_LBUTTONDOWN => {
            unsafe {
                (*(raw as *mut CtrlVisual)).pressed = true;
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            unsafe { call_prev(prev, hwnd, msg, wparam, lparam) }
        }
        WM_LBUTTONUP => {
            let captured = unsafe { GetCapture() == hwnd };
            let inside = point_inside_client(hwnd, lparam);
            unsafe {
                let vis = &mut *(raw as *mut CtrlVisual);
                let was_pressed = vis.pressed;
                vis.pressed = false;
                if was_pressed && captured && inside && is_toggleable(vis.kind) {
                    vis.checked = !vis.checked;
                }
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            unsafe { call_prev(prev, hwnd, msg, wparam, lparam) }
        }
        WM_KEYDOWN if wparam.0 == VK_SPACE.0 as usize => {
            unsafe {
                (*(raw as *mut CtrlVisual)).pressed = true;
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            unsafe { call_prev(prev, hwnd, msg, wparam, lparam) }
        }
        WM_KEYUP if wparam.0 == VK_SPACE.0 as usize => {
            unsafe {
                let vis = &mut *(raw as *mut CtrlVisual);
                let was_pressed = vis.pressed;
                vis.pressed = false;
                if was_pressed && is_toggleable(vis.kind) {
                    vis.checked = !vis.checked;
                }
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            unsafe { call_prev(prev, hwnd, msg, wparam, lparam) }
        }
        WM_CAPTURECHANGED | WM_CANCELMODE => {
            unsafe {
                (*(raw as *mut CtrlVisual)).pressed = false;
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            unsafe { call_prev(prev, hwnd, msg, wparam, lparam) }
        }
        WM_ENABLE | WM_SETFOCUS | WM_KILLFOCUS | WM_SETTEXT | WM_SETFONT => {
            if msg == WM_KILLFOCUS {
                unsafe { (*(raw as *mut CtrlVisual)).pressed = false };
            }
            let r = unsafe { call_prev(prev, hwnd, msg, wparam, lparam) };
            unsafe {
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            r
        }
        _ => unsafe { call_prev(prev, hwnd, msg, wparam, lparam) },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cartoon_button_corners_are_exact_colorkey_and_opaque_center() {
        let key = [255, 0, 255, 255];
        for primary in [false, true] {
            let f = render_cartoon_button_frame(84, 28, 1.0, key, primary, ControlState::default())
                .expect("cartoon frame");
            assert_eq!(&f.rgba[0..4], &key);
            assert_eq!(&f.rgba[(83 * 4)..(84 * 4)], &key);
            let center = (14 * 84 + 42) * 4;
            assert_eq!(f.rgba[center + 3], 255);
            assert_ne!(&f.rgba[center..center + 4], &key);
        }
    }
}
