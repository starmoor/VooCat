//! macOS 15 风格自定义下拉选择框（`VooCatDropdown`）：圆角表面 + 右侧双箭头徽章 + 磨砂弹出列表。
//! 兼容 `CB_GETCURSEL` / `CB_SETCURSEL` 查询与 `CBN_SELCHANGE` 通知，支持鼠标点击与键盘上下/空格/回车操作。

use whisker_render::ui::{
    colorref,
    controls::{ControlState, DROPDOWN_CHEVRON_RESERVE, render_dropdown_frame},
};
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, DrawTextW,
    EndPaint, HBRUSH, HFONT, HGDIOBJ, InvalidateRect, PAINTSTRUCT, SelectObject, SetBkMode,
    SetTextColor, TRANSPARENT,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    IsWindowEnabled, SetFocus, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent, VK_DOWN, VK_END,
    VK_HOME, VK_RETURN, VK_SPACE, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CB_GETCURSEL, CB_SETCURSEL, CBN_SELCHANGE, CreateWindowExW, DLGC_WANTARROWS, DefWindowProcW,
    GWLP_USERDATA, GetClientRect, GetDlgCtrlID, GetParent, GetWindowLongPtrW, GetWindowRect, HMENU,
    SendMessageW, SetWindowLongPtrW, WINDOW_EX_STYLE, WINDOW_STYLE, WM_COMMAND, WM_ENABLE,
    WM_ERASEBKGND, WM_GETDLGCODE, WM_KEYDOWN, WM_KILLFOCUS, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEMOVE, WM_NCDESTROY, WM_PAINT, WM_SETFOCUS, WNDCLASS_STYLES, WS_CHILD, WS_TABSTOP,
    WS_VISIBLE,
};
use windows::core::{PCWSTR, w};

use super::{SurfaceRole, WM_MOUSELEAVE_MSG, blit_frame, dpi_scale, menu, scale_dpi, theme};

pub(crate) const CLASS_NAME_STR: &str = "VooCatDropdown";
const CLASS_NAME: PCWSTR = w!("VooCatDropdown");

/// 创建自绘下拉选择框所需的逻辑尺寸与选项列表。
pub(crate) struct DropdownSpec<'a> {
    pub(crate) labels: &'a [&'a str],
    pub(crate) selected: usize,
    pub(crate) bg: SurfaceRole,
    pub(crate) x: i32,
    pub(crate) y: i32,
    pub(crate) w: i32,
    pub(crate) h: i32,
    pub(crate) id: i32,
}

struct DropdownState {
    labels: Vec<String>,
    selected: usize,
    hovered: bool,
    pressed: bool,
    focused: bool,
    open: bool,
    bg: SurfaceRole,
    font: HFONT,
    dpi: i32,
}

/// 创建并挂载一个 macOS 15 风格自绘下拉选择框（`font` 句柄需由调用方保持存活）。
pub(crate) unsafe fn create_dropdown(
    parent: HWND,
    inst: HINSTANCE,
    font: HFONT,
    dpi: i32,
    spec: &DropdownSpec<'_>,
) -> HWND {
    let _ = unsafe {
        crate::register_window_class(
            CLASS_NAME,
            inst,
            WNDCLASS_STYLES(0),
            Some(dropdown_proc),
            HBRUSH::default(),
        )
    };
    let count = spec.labels.len().max(1);
    let state = Box::new(DropdownState {
        labels: spec.labels.iter().map(|s| (*s).to_string()).collect(),
        selected: spec.selected.min(count - 1),
        hovered: false,
        pressed: false,
        focused: false,
        open: false,
        bg: spec.bg,
        font,
        dpi: dpi.max(96),
    });
    let hwnd = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            CLASS_NAME,
            PCWSTR::null(),
            WINDOW_STYLE(WS_CHILD.0 | WS_VISIBLE.0 | WS_TABSTOP.0),
            scale_dpi(spec.x, dpi),
            scale_dpi(spec.y, dpi),
            scale_dpi(spec.w, dpi),
            scale_dpi(spec.h, dpi),
            Some(parent),
            Some(HMENU(spec.id as isize as *mut core::ffi::c_void)),
            Some(inst),
            None,
        )
    }
    .unwrap_or_default();
    if hwnd.is_invalid() {
        return hwnd;
    }
    unsafe {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(state) as isize);
    }
    hwnd
}

/// 在 `WM_DPICHANGED` 后同步刷新字体与 DPI。
pub(crate) unsafe fn update_style(hwnd: HWND, font: HFONT, dpi: i32) {
    if hwnd.is_invalid() {
        return;
    }
    let raw = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) };
    if raw != 0 {
        unsafe {
            let st = &mut *(raw as *mut DropdownState);
            st.font = font;
            st.dpi = dpi.max(96);
            let _ = InvalidateRect(Some(hwnd), None, false);
        }
    }
}

/// 动态更新指定下拉项的展示文案（用于切换字体时实时刷新「自动（15px）」等标注）。
pub(crate) unsafe fn set_item_label(hwnd: HWND, idx: usize, label: &str) {
    if hwnd.is_invalid() {
        return;
    }
    let raw = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) };
    if raw != 0 {
        unsafe {
            let st = &mut *(raw as *mut DropdownState);
            if let Some(slot) = st.labels.get_mut(idx) {
                slot.clear();
                slot.push_str(label);
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
        }
    }
}

unsafe fn notify_change(hwnd: HWND) {
    let Ok(parent) = (unsafe { GetParent(hwnd) }) else {
        return;
    };
    let id = unsafe { GetDlgCtrlID(hwnd) } as usize & 0xFFFF;
    let wp = WPARAM(((CBN_SELCHANGE as usize) << 16) | id);
    unsafe {
        SendMessageW(parent, WM_COMMAND, Some(wp), Some(LPARAM(hwnd.0 as isize)));
    }
}

unsafe fn open_popup(hwnd: HWND) {
    let raw = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) };
    if raw == 0 {
        return;
    }
    let (items, dpi) = unsafe {
        let st = &mut *(raw as *mut DropdownState);
        if st.open || st.labels.is_empty() {
            return;
        }
        st.open = true;
        st.pressed = false;
        let items: Vec<String> = st
            .labels
            .iter()
            .enumerate()
            .map(|(i, label)| {
                if i == st.selected {
                    format!("[x] {label}")
                } else {
                    label.clone()
                }
            })
            .collect();
        let dpi = st.dpi;
        let _ = InvalidateRect(Some(hwnd), None, false);
        (items, dpi)
    };
    let mut rc = RECT::default();
    if unsafe { GetWindowRect(hwnd, &mut rc).is_err() } {
        let raw = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) };
        if raw != 0 {
            unsafe {
                (*(raw as *mut DropdownState)).open = false;
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
        }
        return;
    }
    let scale = dpi_scale(dpi);
    let min_logical_w = ((rc.right - rc.left).max(0) as f32 / scale).max(110.0);
    let refs: Vec<&str> = items.iter().map(String::as_str).collect();
    let owner = unsafe { GetParent(hwnd) }.unwrap_or(hwnd);
    let picked = menu::popup_anchored(owner, rc, &refs, min_logical_w)
        .ok()
        .flatten()
        .flatten();

    let raw = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) };
    if raw == 0 {
        return;
    }
    let changed = unsafe {
        let st = &mut *(raw as *mut DropdownState);
        st.open = false;
        st.hovered = false;
        let mut changed = false;
        if let Some(idx) = picked
            && idx < st.labels.len()
            && idx != st.selected
        {
            st.selected = idx;
            changed = true;
        }
        let _ = InvalidateRect(Some(hwnd), None, false);
        changed
    };
    if changed {
        unsafe { notify_change(hwnd) };
    }
}

unsafe fn paint(hwnd: HWND, st: &DropdownState) {
    let mut ps = PAINTSTRUCT::default();
    let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
    if !hdc.is_invalid() {
        let mut rc = RECT::default();
        if unsafe { GetClientRect(hwnd, &mut rc).is_ok() } {
            let pw = rc.right.saturating_sub(rc.left).max(0) as u32;
            let ph = rc.bottom.saturating_sub(rc.top).max(0) as u32;
            let scale = dpi_scale(st.dpi);
            let disabled = unsafe { !IsWindowEnabled(hwnd).as_bool() };
            let t = theme::current();
            let render_state = ControlState {
                hovered: st.hovered,
                pressed: st.pressed,
                focused: st.focused,
                disabled,
                checked: st.open,
            };
            if let Some(frame) =
                render_dropdown_frame(pw, ph, scale, st.bg.color(t), t, render_state)
            {
                unsafe { blit_frame(hdc, 0, 0, &frame) };
            }
            if let Some(label) = st.labels.get(st.selected) {
                let fg = if disabled {
                    t.text_disabled
                } else {
                    t.text_primary
                };
                unsafe {
                    SetBkMode(hdc, TRANSPARENT);
                    SetTextColor(hdc, COLORREF(colorref(fg)));
                }
                let prev = if !st.font.is_invalid() {
                    unsafe { SelectObject(hdc, HGDIOBJ(st.font.0)) }
                } else {
                    HGDIOBJ::default()
                };
                let mut text_rc = RECT {
                    left: scale_dpi(10, st.dpi),
                    top: 0,
                    right: (pw as i32 - (DROPDOWN_CHEVRON_RESERVE * scale).round() as i32)
                        .max(scale_dpi(12, st.dpi)),
                    bottom: ph as i32,
                };
                let mut wide: Vec<u16> = label.encode_utf16().collect();
                unsafe {
                    let _ = DrawTextW(
                        hdc,
                        &mut wide,
                        &mut text_rc,
                        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS,
                    );
                }
                if !prev.is_invalid() {
                    unsafe { SelectObject(hdc, prev) };
                }
            }
        }
    }
    unsafe {
        let _ = EndPaint(hwnd, &ps);
    }
}

unsafe extern "system" fn dropdown_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(|| unsafe { dropdown_proc_inner(hwnd, msg, wparam, lparam) })
        .unwrap_or_else(|_| unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) })
}

unsafe fn dropdown_proc_inner(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let raw = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) };
    if raw == 0 {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    let st = unsafe { &mut *(raw as *mut DropdownState) };

    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            unsafe { paint(hwnd, st) };
            LRESULT(0)
        }
        CB_GETCURSEL => LRESULT(st.selected as isize),
        CB_SETCURSEL => {
            let idx = wparam.0;
            if idx < st.labels.len() && idx != st.selected {
                st.selected = idx;
                unsafe {
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
            }
            LRESULT(st.selected as isize)
        }
        WM_GETDLGCODE => LRESULT(DLGC_WANTARROWS as isize),
        WM_SETFOCUS => {
            st.focused = true;
            unsafe {
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            LRESULT(0)
        }
        WM_KILLFOCUS => {
            st.focused = false;
            st.pressed = false;
            unsafe {
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            LRESULT(0)
        }
        WM_ENABLE => {
            st.hovered = false;
            st.pressed = false;
            unsafe {
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            if !st.hovered {
                st.hovered = true;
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
            LRESULT(0)
        }
        WM_MOUSELEAVE_MSG => {
            st.hovered = false;
            st.pressed = false;
            unsafe {
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            if unsafe { !IsWindowEnabled(hwnd).as_bool() } {
                return LRESULT(0);
            }
            unsafe {
                let _ = SetFocus(Some(hwnd));
            }
            st.pressed = true;
            unsafe {
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let was_pressed = st.pressed;
            st.pressed = false;
            unsafe {
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            if was_pressed && unsafe { IsWindowEnabled(hwnd).as_bool() } {
                unsafe { open_popup(hwnd) };
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            if unsafe { !IsWindowEnabled(hwnd).as_bool() } || st.labels.is_empty() {
                return LRESULT(0);
            }
            let vk = wparam.0 as u16;
            if vk == VK_SPACE.0 || vk == VK_RETURN.0 {
                unsafe { open_popup(hwnd) };
                return LRESULT(0);
            }
            let next = if vk == VK_UP.0 {
                st.selected.saturating_sub(1)
            } else if vk == VK_DOWN.0 {
                (st.selected + 1).min(st.labels.len() - 1)
            } else if vk == VK_HOME.0 {
                0
            } else if vk == VK_END.0 {
                st.labels.len() - 1
            } else {
                return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
            };
            if next != st.selected {
                st.selected = next;
                unsafe {
                    let _ = InvalidateRect(Some(hwnd), None, false);
                    notify_change(hwnd);
                }
            }
            LRESULT(0)
        }
        WM_NCDESTROY => {
            unsafe {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                drop(Box::from_raw(raw as *mut DropdownState));
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}
