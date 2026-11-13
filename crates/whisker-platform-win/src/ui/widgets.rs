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
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateSolidBrush, DT_CALCRECT, DT_CENTER, DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_SINGLELINE,
    DT_VCENTER, DeleteObject, DrawTextW, FillRect, HFONT, HGDIOBJ, InvalidateRect, ScreenToClient,
    SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
};
use windows::Win32::UI::Controls::{
    DRAWITEMSTRUCT, ODS_DISABLED, ODS_FOCUS, ODS_NOFOCUSRECT, ODS_SELECTED,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent, VK_SPACE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallWindowProcW, DefWindowProcW, GWLP_USERDATA, GWLP_WNDPROC, GetClientRect, GetWindowLongPtrW,
    GetWindowRect, IDC_HAND, LoadCursorW, SendMessageW, SetCursor, SetWindowLongPtrW,
    WM_CANCELMODE, WM_CAPTURECHANGED, WM_ENABLE, WM_ERASEBKGND, WM_GETFONT, WM_KEYDOWN, WM_KEYUP,
    WM_KILLFOCUS, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_NCDESTROY,
    WM_SETCURSOR, WM_SETFOCUS, WM_SETFONT, WM_SETTEXT, WNDPROC,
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
    /// 毛玻璃浮窗透明外角按钮：将透明底按钮帧合成到父窗磨砂切片，消除四角直角底框。
    FrostedPush {
        kind: ButtonKind,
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
    /// 纯文字蓝色链接；`bg = None` 时贴入父窗磨砂切片透出 80% 模糊底。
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
    let hi_inset = (rad * 0.55).max(5.0);
    if !state.disabled && body.w > hi_inset * 2.0 + 4.0 {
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

/// 查询已挂载 `BS_OWNERDRAW` 控件绑定的父表面语义底色（用于 `WM_CTLCOLORBTN` 对齐卡片或底板）。
pub(crate) unsafe fn surface_role(hwnd: HWND) -> Option<SurfaceRole> {
    if hwnd.is_invalid() {
        return None;
    }
    let target = widget_proc as *const () as isize;
    // SAFETY: 先校验窗口过程确为 `widget_proc`，确保 `GWLP_USERDATA` 指向本模块分配的 `CtrlVisual`。
    unsafe {
        if GetWindowLongPtrW(hwnd, GWLP_WNDPROC) != target {
            return None;
        }
        let raw = GetWindowLongPtrW(hwnd, GWLP_USERDATA);
        (raw != 0).then(|| match (*(raw as *const CtrlVisual)).kind {
            WidgetKind::Push { bg, .. }
            | WidgetKind::Toggle { bg, .. }
            | WidgetKind::Checkbox { bg } => Some(bg),
            WidgetKind::Link { bg } => bg,
            WidgetKind::FrostedPush { .. } | WidgetKind::Cartoon { .. } => None,
        })?
    }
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
                (vis.kind, vis.checked) = (kind, checked);
                let _ = InvalidateRect(Some(hwnd), None, false);
                return;
            }
        }
        let ptr = Box::into_raw(Box::new(CtrlVisual {
            kind,
            prev_proc: None,
            hovered: false,
            pressed: false,
            checked,
        }));
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, ptr as isize);
        let prev = SetWindowLongPtrW(hwnd, GWLP_WNDPROC, target);
        (*ptr).prev_proc = std::mem::transmute::<isize, WNDPROC>(prev);
    }
}

/// 将预乘 RGBA 源帧按 Porter-Duff source-over 合成到不透明磨砂背板切片上。
fn composite_premul_over(dst: &mut Frame, src: &Frame) {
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
unsafe fn slice_backdrop(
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

/// 在父窗口 `WM_DRAWITEM` 中绘制单个已挂载的 `BS_OWNERDRAW` 控件。
pub(crate) unsafe fn draw_owner_item(dis: &DRAWITEMSTRUCT, dpi: i32) -> bool {
    unsafe { draw_owner_item_with_backdrop(dis, dpi, HWND::default(), None) }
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

fn is_toggleable(kind: WidgetKind) -> bool {
    matches!(
        kind,
        WidgetKind::Toggle { .. } | WidgetKind::Checkbox { .. }
    )
}

fn point_inside_client(hwnd: HWND, lparam: LPARAM) -> bool {
    let (x, y) = (
        (lparam.0 & 0xFFFF) as i16 as i32,
        ((lparam.0 >> 16) & 0xFFFF) as i16 as i32,
    );
    let mut rc = RECT::default();
    unsafe {
        GetClientRect(hwnd, &mut rc).is_ok()
            && x >= rc.left
            && x < rc.right
            && y >= rc.top
            && y < rc.bottom
    }
}

unsafe fn call_prev(prev: WNDPROC, hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if prev.is_some() {
            CallWindowProcW(prev, hwnd, msg, wp, lp)
        } else {
            DefWindowProcW(hwnd, msg, wp, lp)
        }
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
                unsafe { SetCursor(Some(cur)) };
                return LRESULT(1);
            }
            unsafe { call_prev(prev, hwnd, msg, wparam, lparam) }
        }
        BM_GETCHECK_MSG => {
            LRESULT(usize::from(unsafe { (*(raw as *const CtrlVisual)).checked }) as isize)
        }
        BM_SETCHECK_MSG => unsafe {
            (*(raw as *mut CtrlVisual)).checked = wparam.0 != 0;
            let _ = InvalidateRect(Some(hwnd), None, false);
            LRESULT(0)
        },
        WM_MOUSEMOVE => {
            if unsafe { !std::mem::replace(&mut (*(raw as *mut CtrlVisual)).hovered, true) } {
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
        WM_MOUSELEAVE_MSG => unsafe {
            let vis = &mut *(raw as *mut CtrlVisual);
            (vis.hovered, vis.pressed) = (false, false);
            let _ = InvalidateRect(Some(hwnd), None, false);
            call_prev(prev, hwnd, msg, wparam, lparam)
        },
        WM_LBUTTONDBLCLK => unsafe { widget_proc(hwnd, WM_LBUTTONDOWN, wparam, lparam) },
        WM_LBUTTONDOWN | WM_KEYDOWN if msg == WM_LBUTTONDOWN || wparam.0 == VK_SPACE.0 as usize => unsafe {
            (*(raw as *mut CtrlVisual)).pressed = true;
            let _ = InvalidateRect(Some(hwnd), None, false);
            call_prev(prev, hwnd, msg, wparam, lparam)
        },
        WM_LBUTTONUP | WM_KEYUP if msg == WM_LBUTTONUP || wparam.0 == VK_SPACE.0 as usize => {
            let trigger = msg == WM_KEYUP
                || (unsafe { GetCapture() == hwnd } && point_inside_client(hwnd, lparam));
            unsafe {
                let vis = &mut *(raw as *mut CtrlVisual);
                if std::mem::replace(&mut vis.pressed, false) && trigger && is_toggleable(vis.kind)
                {
                    vis.checked = !vis.checked;
                }
                let _ = InvalidateRect(Some(hwnd), None, false);
                call_prev(prev, hwnd, msg, wparam, lparam)
            }
        }
        WM_CAPTURECHANGED | WM_CANCELMODE => unsafe {
            (*(raw as *mut CtrlVisual)).pressed = false;
            let _ = InvalidateRect(Some(hwnd), None, false);
            call_prev(prev, hwnd, msg, wparam, lparam)
        },
        WM_ENABLE | WM_SETFOCUS | WM_KILLFOCUS | WM_SETTEXT | WM_SETFONT => unsafe {
            if msg == WM_KILLFOCUS {
                (*(raw as *mut CtrlVisual)).pressed = false;
            }
            let r = call_prev(prev, hwnd, msg, wparam, lparam);
            let _ = InvalidateRect(Some(hwnd), None, false);
            r
        },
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
