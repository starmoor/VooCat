//! macOS 15 风格自定义分段控件（`VooCatSegmented`）：凹槽轨道 + 悬浮白色选中胶囊。
//! 兼容 `CB_GETCURSEL` 查询与 `CBN_SELCHANGE` 通知，支持鼠标悬停点击与左右/Home/End 方向键切换。

use std::mem::size_of;

use whisker_render::ui::{
    colorref,
    controls::{SegmentedState, render_segmented_frame},
};
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, DT_CENTER, DT_END_ELLIPSIS, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, DrawTextW,
    EndPaint, HBRUSH, HFONT, HGDIOBJ, InvalidateRect, PAINTSTRUCT, SelectObject, SetBkMode,
    SetTextColor, TRANSPARENT,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetCapture, IsWindowEnabled, ReleaseCapture, SetCapture, SetFocus, TME_LEAVE, TRACKMOUSEEVENT,
    TrackMouseEvent, VK_DOWN, VK_END, VK_HOME, VK_LEFT, VK_RIGHT, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CB_GETCURSEL, CB_SETCURSEL, CBN_SELCHANGE, CreateWindowExW, DLGC_WANTARROWS, DefWindowProcW,
    GWLP_USERDATA, GetClientRect, GetDlgCtrlID, GetParent, GetWindowLongPtrW, HMENU, SendMessageW,
    SetWindowLongPtrW, WINDOW_EX_STYLE, WINDOW_STYLE, WM_CAPTURECHANGED, WM_COMMAND, WM_ENABLE,
    WM_ERASEBKGND, WM_GETDLGCODE, WM_KEYDOWN, WM_KILLFOCUS, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEMOVE, WM_NCDESTROY, WM_PAINT, WM_SETFOCUS, WNDCLASS_STYLES, WS_CHILD, WS_TABSTOP,
    WS_VISIBLE,
};
use windows::core::{PCWSTR, w};

use super::{SurfaceRole, WM_MOUSELEAVE_MSG, blit_frame, dpi_scale, scale_dpi, theme};

pub(crate) const CLASS_NAME_STR: &str = "VooCatSegmented";
const CLASS_NAME: PCWSTR = w!("VooCatSegmented");

/// 创建分段控件所需的逻辑尺寸与选项描述。
pub(crate) struct SegmentedSpec<'a> {
    pub(crate) labels: &'a [&'a str],
    pub(crate) selected: usize,
    pub(crate) bg: SurfaceRole,
    pub(crate) x: i32,
    pub(crate) y: i32,
    pub(crate) w: i32,
    pub(crate) h: i32,
    pub(crate) id: i32,
}

struct SegState {
    labels: Vec<String>,
    selected: usize,
    hovered: Option<usize>,
    pressed: Option<usize>,
    focused: bool,
    bg: SurfaceRole,
    font_normal: HFONT,
    font_selected: HFONT,
    dpi: i32,
}

/// 创建并挂载一个 macOS 15 风格分段控件（`fonts` 为 `(常规, 半粗)` 句柄，需由调用方保持存活）。
pub(crate) unsafe fn create_segmented(
    parent: HWND,
    inst: HINSTANCE,
    fonts: (HFONT, HFONT),
    dpi: i32,
    spec: &SegmentedSpec<'_>,
) -> HWND {
    let _ = unsafe {
        crate::register_window_class(
            CLASS_NAME,
            inst,
            WNDCLASS_STYLES(0),
            Some(seg_proc),
            HBRUSH::default(),
        )
    };
    let count = spec.labels.len().max(1);
    let state = Box::new(SegState {
        labels: spec.labels.iter().map(|s| (*s).to_string()).collect(),
        selected: spec.selected.min(count - 1),
        hovered: None,
        pressed: None,
        focused: false,
        bg: spec.bg,
        font_normal: fonts.0,
        font_selected: fonts.1,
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

/// 读取当前选中段索引。
pub(crate) unsafe fn get_sel(hwnd: HWND) -> usize {
    if hwnd.is_invalid() {
        return 0;
    }
    unsafe { SendMessageW(hwnd, CB_GETCURSEL, None, None).0.max(0) as usize }
}

/// 在 `WM_DPICHANGED` 后同步刷新字体与 DPI。
pub(crate) unsafe fn update_style(hwnd: HWND, fonts: (HFONT, HFONT), dpi: i32) {
    if hwnd.is_invalid() {
        return;
    }
    let raw = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) };
    if raw != 0 {
        unsafe {
            let st = &mut *(raw as *mut SegState);
            st.font_normal = fonts.0;
            st.font_selected = fonts.1;
            st.dpi = dpi.max(96);
            let _ = InvalidateRect(Some(hwnd), None, false);
        }
    }
}

fn hit_index(x: i32, width: i32, scale: f32, count: usize) -> Option<usize> {
    if count == 0 || width <= 0 {
        return None;
    }
    let pad = 2.5 * scale;
    let inner = (width as f32 - pad * 2.0).max(1.0);
    let rel = x as f32 - pad;
    if rel < 0.0 || rel >= inner {
        return None;
    }
    Some(((rel / (inner / count as f32)) as usize).min(count - 1))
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

unsafe fn paint(hwnd: HWND, st: &SegState) {
    let mut ps = PAINTSTRUCT::default();
    let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
    if !hdc.is_invalid() {
        let mut rc = RECT::default();
        if unsafe { GetClientRect(hwnd, &mut rc).is_ok() } {
            let pw = rc.right.saturating_sub(rc.left).max(0) as u32;
            let ph = rc.bottom.saturating_sub(rc.top).max(0) as u32;
            let scale = dpi_scale(st.dpi);
            let disabled = unsafe { !IsWindowEnabled(hwnd).as_bool() };
            let count = st.labels.len().max(1);
            let render_state = SegmentedState {
                count,
                selected: st.selected.min(count - 1),
                hovered: st.hovered,
                pressed: st.pressed,
                focused: st.focused,
                disabled,
            };
            let t = theme::current();
            let bg_rgba = st.bg.color(t);
            if let Some(frame) = render_segmented_frame(pw, ph, scale, bg_rgba, t, render_state) {
                unsafe { blit_frame(hdc, 0, 0, &frame) };
            }
            let pad = 2.5 * scale;
            let inner_w = (pw as f32 - pad * 2.0).max(1.0);
            let seg_w = inner_w / count as f32;
            let fg = if disabled {
                t.text_disabled
            } else {
                t.text_primary
            };
            unsafe {
                SetBkMode(hdc, TRANSPARENT);
                SetTextColor(hdc, COLORREF(colorref(fg)));
            }
            let mut prev_font = HGDIOBJ::default();
            for (i, label) in st.labels.iter().enumerate() {
                let font = if i == render_state.selected {
                    st.font_selected
                } else {
                    st.font_normal
                };
                if !font.is_invalid() {
                    let old = unsafe { SelectObject(hdc, HGDIOBJ(font.0)) };
                    if prev_font.is_invalid() {
                        prev_font = old;
                    }
                }
                let mut seg_rc = RECT {
                    left: (pad + seg_w * i as f32).round() as i32 + scale_dpi(4, st.dpi),
                    top: 0,
                    right: (pad + seg_w * (i + 1) as f32).round() as i32 - scale_dpi(4, st.dpi),
                    bottom: ph as i32,
                };
                let mut wide: Vec<u16> = label.encode_utf16().collect();
                unsafe {
                    let _ = DrawTextW(
                        hdc,
                        &mut wide,
                        &mut seg_rc,
                        DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS,
                    );
                }
            }
            if !prev_font.is_invalid() {
                unsafe { SelectObject(hdc, prev_font) };
            }
        }
    }
    unsafe {
        let _ = EndPaint(hwnd, &ps);
    }
}

/// 松开鼠标时根据按下记录与命中索引决定是否切换选中项。
fn finish_click(pressed: Option<usize>, hit: Option<usize>, selected: usize) -> Option<usize> {
    let idx = pressed?;
    (Some(idx) == hit && idx != selected).then_some(idx)
}

unsafe extern "system" fn seg_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        // SAFETY: 同一 UI 线程且参数由 Win32 消息派发传入。
        unsafe { seg_proc_inner(hwnd, msg, wparam, lparam) }
    }))
    .unwrap_or_else(|_| {
        // SAFETY: 捕获 panic 后交还默认窗口过程，避免跨 FFI 展开。
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    })
}

unsafe fn seg_proc_inner(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let raw = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) };
    if raw == 0 {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    if msg == WM_NCDESTROY {
        unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0) };
        drop(unsafe { Box::from_raw(raw as *mut SegState) });
        return LRESULT(0);
    }
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_GETDLGCODE => LRESULT(DLGC_WANTARROWS as isize),
        CB_GETCURSEL => {
            let sel = unsafe { (*(raw as *const SegState)).selected };
            LRESULT(sel as isize)
        }
        CB_SETCURSEL => {
            unsafe {
                let st = &mut *(raw as *mut SegState);
                let count = st.labels.len().max(1);
                st.selected = wparam.0.min(count - 1);
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            LRESULT(unsafe { (*(raw as *const SegState)).selected } as isize)
        }
        WM_PAINT => {
            unsafe { paint(hwnd, &*(raw as *const SegState)) };
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let mut rc = RECT::default();
            let _ = unsafe { GetClientRect(hwnd, &mut rc) };
            let (need_track, changed) = unsafe {
                let st = &mut *(raw as *mut SegState);
                let was_none = st.hovered.is_none();
                let next = hit_index(x, rc.right, dpi_scale(st.dpi), st.labels.len());
                let ch = next != st.hovered;
                st.hovered = next;
                (was_none && next.is_some(), ch)
            };
            if need_track {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                unsafe {
                    let _ = TrackMouseEvent(&mut tme);
                }
            }
            if changed {
                unsafe {
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE_MSG => {
            unsafe {
                let st = &mut *(raw as *mut SegState);
                if st.hovered.take().is_some() {
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let mut rc = RECT::default();
            // SAFETY: 同一 UI 线程；`SetFocus`/`SetCapture` 可能触发重入销毁，之后重新读取 `GWLP_USERDATA`。
            unsafe {
                let _ = GetClientRect(hwnd, &mut rc);
                let _ = SetFocus(Some(hwnd));
                let _ = SetCapture(hwnd);
                let cur = GetWindowLongPtrW(hwnd, GWLP_USERDATA);
                if cur == 0 {
                    return LRESULT(0);
                }
                let st = &mut *(cur as *mut SegState);
                st.pressed = hit_index(x, rc.right, dpi_scale(st.dpi), st.labels.len());
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let mut rc = RECT::default();
            // SAFETY: 先在 `ReleaseCapture` 同步发送 `WM_CAPTURECHANGED` 前取出 `pressed`，释放捕获后再重读 `GWLP_USERDATA`。
            let changed = unsafe {
                let _ = GetClientRect(hwnd, &mut rc);
                let pressed = (*(raw as *mut SegState)).pressed.take();
                if GetCapture() == hwnd {
                    let _ = ReleaseCapture();
                }
                let cur = GetWindowLongPtrW(hwnd, GWLP_USERDATA);
                if cur == 0 {
                    return LRESULT(0);
                }
                let st = &mut *(cur as *mut SegState);
                let hit = hit_index(x, rc.right, dpi_scale(st.dpi), st.labels.len());
                let next = finish_click(pressed, hit, st.selected);
                if let Some(idx) = next {
                    st.selected = idx;
                }
                let _ = InvalidateRect(Some(hwnd), None, false);
                next.is_some()
            };
            if changed {
                // SAFETY: 不再持有 `SegState` 引用，可安全向父窗口发送 `CBN_SELCHANGE`。
                unsafe { notify_change(hwnd) };
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let changed = unsafe {
                let st = &mut *(raw as *mut SegState);
                let count = st.labels.len().max(1);
                let vk = wparam.0 as u16;
                let next = if vk == VK_LEFT.0 || vk == VK_UP.0 {
                    st.selected.saturating_sub(1)
                } else if vk == VK_RIGHT.0 || vk == VK_DOWN.0 {
                    (st.selected + 1).min(count - 1)
                } else if vk == VK_HOME.0 {
                    0
                } else if vk == VK_END.0 {
                    count - 1
                } else {
                    st.selected
                };
                if next != st.selected {
                    st.selected = next;
                    true
                } else {
                    false
                }
            };
            if changed {
                unsafe {
                    let _ = InvalidateRect(Some(hwnd), None, false);
                    notify_change(hwnd);
                }
            }
            LRESULT(0)
        }
        WM_SETFOCUS | WM_KILLFOCUS | WM_ENABLE | WM_CAPTURECHANGED => {
            unsafe {
                let st = &mut *(raw as *mut SegState);
                if msg == WM_SETFOCUS {
                    st.focused = true;
                } else if msg == WM_KILLFOCUS {
                    st.focused = false;
                    st.pressed = None;
                } else if msg == WM_CAPTURECHANGED {
                    st.pressed = None;
                }
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

#[cfg(test)]
mod tests {
    use super::finish_click;

    #[test]
    fn finish_click_commits_only_on_matching_new_segment() {
        assert_eq!(finish_click(Some(1), Some(1), 0), Some(1));
        assert_eq!(finish_click(Some(1), Some(1), 1), None);
        assert_eq!(finish_click(Some(1), Some(0), 0), None);
        assert_eq!(finish_click(None, Some(1), 0), None);
        assert_eq!(finish_click(Some(1), None, 0), None);
    }
}
