//! macOS 15 风格自定义滑块控件（`VooCatSlider`）：圆角轨道 + 圆形把手 + 右侧实时数值标签。
//! 支持鼠标点击拖拽、可选默认刻度吸附、悬停反馈与左右/Home/End 方向键微调，值变更时向父窗口发送 `CBN_SELCHANGE`。

use std::mem::size_of;

use whisker_render::ui::{
    colorref,
    controls::{SLIDER_VALUE_RESERVE, SliderState, render_slider_frame, slider_track_bounds},
};
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, DT_NOPREFIX, DT_RIGHT, DT_SINGLELINE, DT_VCENTER, DrawTextW, EndPaint, HBRUSH,
    HFONT, HGDIOBJ, InvalidateRect, PAINTSTRUCT, SelectObject, SetBkMode, SetTextColor,
    TRANSPARENT,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetCapture, IsWindowEnabled, ReleaseCapture, SetCapture, SetFocus, TME_LEAVE, TRACKMOUSEEVENT,
    TrackMouseEvent, VK_DOWN, VK_END, VK_HOME, VK_LEFT, VK_RIGHT, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CBN_SELCHANGE, CreateWindowExW, DLGC_WANTARROWS, DefWindowProcW, GWLP_USERDATA, GetClientRect,
    GetDlgCtrlID, GetParent, GetWindowLongPtrW, HMENU, SendMessageW, SetWindowLongPtrW,
    WINDOW_EX_STYLE, WINDOW_STYLE, WM_CAPTURECHANGED, WM_COMMAND, WM_ENABLE, WM_ERASEBKGND,
    WM_GETDLGCODE, WM_KEYDOWN, WM_KILLFOCUS, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
    WM_NCDESTROY, WM_PAINT, WM_SETFOCUS, WNDCLASS_STYLES, WS_CHILD, WS_TABSTOP, WS_VISIBLE,
};
use windows::core::{PCWSTR, w};

use super::{SurfaceRole, WM_MOUSELEAVE_MSG, blit_frame, dpi_scale, scale_dpi, theme};

const CLASS_NAME: PCWSTR = w!("VooCatSlider");
const WM_SLIDER_GETVAL: u32 = 0x0400 + 0x201;

/// 创建滑块控件所需的逻辑尺寸与数值范围描述。
pub(crate) struct SliderSpec {
    pub(crate) min: i32,
    pub(crate) max: i32,
    pub(crate) step: i32,
    pub(crate) value: i32,
    pub(crate) snap_value: Option<i32>,
    pub(crate) suffix: &'static str,
    pub(crate) bg: SurfaceRole,
    pub(crate) x: i32,
    pub(crate) y: i32,
    pub(crate) w: i32,
    pub(crate) h: i32,
    pub(crate) id: i32,
}

struct SliderCtrlState {
    min: i32,
    max: i32,
    step: i32,
    value: i32,
    snap_value: Option<i32>,
    suffix: &'static str,
    hovered: bool,
    dragging: bool,
    focused: bool,
    bg: SurfaceRole,
    font: HFONT,
    dpi: i32,
}

impl SliderCtrlState {
    fn clamp_step(&self, raw: i32) -> i32 {
        let step = self.step.max(1);
        let clamped = raw.clamp(self.min, self.max);
        let offset = clamped - self.min;
        let snapped = self.min + ((offset + step / 2) / step) * step;
        snapped.clamp(self.min, self.max)
    }

    fn ratio_for(&self, val: i32) -> f32 {
        let span = (self.max - self.min).max(1) as f32;
        ((val - self.min) as f32 / span).clamp(0.0, 1.0)
    }

    fn value_from_x(&self, x_px: i32, width_px: i32) -> i32 {
        let scale = dpi_scale(self.dpi);
        let lw = (width_px.max(1) as f32) / scale;
        let (x0, x1) = slider_track_bounds(lw);
        let lx = (x_px as f32) / scale;
        let ratio = ((lx - x0) / (x1 - x0).max(1.0)).clamp(0.0, 1.0);
        let raw = self.min as f32 + ratio * (self.max - self.min) as f32;
        let mut val = self.clamp_step(raw.round() as i32);
        if let Some(snap) = self.snap_value {
            let tol = self.step.max(1);
            if (val - snap).abs() <= tol && (raw - snap as f32).abs() <= (tol as f32 * 0.75) {
                val = snap.clamp(self.min, self.max);
            }
        }
        val
    }
}

/// 创建并挂载一个 macOS 15 风格滑块控件（`font` 句柄须由调用方保持存活）。
pub(crate) unsafe fn create_slider(
    parent: HWND,
    inst: HINSTANCE,
    font: HFONT,
    dpi: i32,
    spec: &SliderSpec,
) -> HWND {
    let _ = unsafe {
        crate::register_window_class(
            CLASS_NAME,
            inst,
            WNDCLASS_STYLES(0),
            Some(slider_proc),
            HBRUSH::default(),
        )
    };
    let min = spec.min.min(spec.max);
    let max = spec.max.max(min + 1);
    let step = spec.step.max(1);
    let mut state = Box::new(SliderCtrlState {
        min,
        max,
        step,
        value: spec.value.clamp(min, max),
        snap_value: spec.snap_value.filter(|&v| v >= min && v <= max),
        suffix: spec.suffix,
        hovered: false,
        dragging: false,
        focused: false,
        bg: spec.bg,
        font,
        dpi: dpi.max(96),
    });
    state.value = state.clamp_step(state.value);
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

/// 读取滑块当前整数值。
pub(crate) unsafe fn get_value(hwnd: HWND) -> i32 {
    if hwnd.is_invalid() {
        return 0;
    }
    unsafe { SendMessageW(hwnd, WM_SLIDER_GETVAL, None, None).0 as i32 }
}

/// 在 `WM_DPICHANGED` 后同步刷新字体与 DPI。
pub(crate) unsafe fn update_style(hwnd: HWND, font: HFONT, dpi: i32) {
    if hwnd.is_invalid() {
        return;
    }
    let raw = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) };
    if raw != 0 {
        unsafe {
            let st = &mut *(raw as *mut SliderCtrlState);
            st.font = font;
            st.dpi = dpi.max(96);
            let _ = InvalidateRect(Some(hwnd), None, false);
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

unsafe fn paint(hwnd: HWND, st: &SliderCtrlState) {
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
            let render_state = SliderState {
                ratio: st.ratio_for(st.value),
                snap_ratio: st.snap_value.map(|v| st.ratio_for(v)),
                hovered: st.hovered,
                pressed: st.dragging,
                focused: st.focused,
                disabled,
            };
            if let Some(frame) = render_slider_frame(pw, ph, scale, st.bg.color(t), t, render_state)
            {
                unsafe { blit_frame(hdc, 0, 0, &frame) };
            }
            let fg = if disabled {
                t.text_disabled
            } else {
                t.text_secondary
            };
            unsafe {
                SetBkMode(hdc, TRANSPARENT);
                SetTextColor(hdc, COLORREF(colorref(fg)));
            }
            let prev_font = if !st.font.is_invalid() {
                unsafe { SelectObject(hdc, HGDIOBJ(st.font.0)) }
            } else {
                HGDIOBJ::default()
            };
            let reserve_px = scale_dpi(SLIDER_VALUE_RESERVE.round() as i32, st.dpi);
            let mut txt_rc = RECT {
                left: (pw as i32 - reserve_px).max(0),
                top: 0,
                right: pw as i32,
                bottom: ph as i32,
            };
            let text = format!("{}{}", st.value, st.suffix);
            let mut wide: Vec<u16> = text.encode_utf16().collect();
            unsafe {
                let _ = DrawTextW(
                    hdc,
                    &mut wide,
                    &mut txt_rc,
                    DT_RIGHT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
                );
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

unsafe extern "system" fn slider_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        slider_proc_inner(hwnd, msg, wparam, lparam)
    }))
    .unwrap_or_else(|_| unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) })
}

unsafe fn slider_proc_inner(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let raw = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) };
    if raw == 0 {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    if msg == WM_NCDESTROY {
        unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0) };
        drop(unsafe { Box::from_raw(raw as *mut SliderCtrlState) });
        return LRESULT(0);
    }
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_GETDLGCODE => LRESULT(DLGC_WANTARROWS as isize),
        WM_SLIDER_GETVAL => {
            let val = unsafe { (*(raw as *const SliderCtrlState)).value };
            LRESULT(val as isize)
        }
        WM_PAINT => {
            unsafe { paint(hwnd, &*(raw as *const SliderCtrlState)) };
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let mut rc = RECT::default();
            let _ = unsafe { GetClientRect(hwnd, &mut rc) };
            let (need_track, redraw, changed) = unsafe {
                let st = &mut *(raw as *mut SliderCtrlState);
                let was_hover = st.hovered;
                st.hovered = true;
                let mut val_changed = false;
                if st.dragging {
                    let next = st.value_from_x(x, rc.right);
                    if next != st.value {
                        st.value = next;
                        val_changed = true;
                    }
                }
                (!was_hover, !was_hover || val_changed, val_changed)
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
            if redraw {
                unsafe {
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
            }
            if changed {
                unsafe { notify_change(hwnd) };
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE_MSG => {
            unsafe {
                let st = &mut *(raw as *mut SliderCtrlState);
                if st.hovered {
                    st.hovered = false;
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let mut rc = RECT::default();
            let changed = unsafe {
                let _ = GetClientRect(hwnd, &mut rc);
                let _ = SetFocus(Some(hwnd));
                let _ = SetCapture(hwnd);
                let cur = GetWindowLongPtrW(hwnd, GWLP_USERDATA);
                if cur == 0 {
                    return LRESULT(0);
                }
                let st = &mut *(cur as *mut SliderCtrlState);
                st.dragging = true;
                let next = st.value_from_x(x, rc.right);
                let ch = next != st.value;
                st.value = next;
                let _ = InvalidateRect(Some(hwnd), None, false);
                ch
            };
            if changed {
                unsafe { notify_change(hwnd) };
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            unsafe {
                (*(raw as *mut SliderCtrlState)).dragging = false;
                if GetCapture() == hwnd {
                    let _ = ReleaseCapture();
                }
                let cur = GetWindowLongPtrW(hwnd, GWLP_USERDATA);
                if cur != 0 {
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let changed = unsafe {
                let st = &mut *(raw as *mut SliderCtrlState);
                let vk = wparam.0 as u16;
                let step = st.step.max(1);
                let next = if vk == VK_LEFT.0 || vk == VK_DOWN.0 {
                    (st.value - step).max(st.min)
                } else if vk == VK_RIGHT.0 || vk == VK_UP.0 {
                    (st.value + step).min(st.max)
                } else if vk == VK_HOME.0 {
                    st.min
                } else if vk == VK_END.0 {
                    st.max
                } else {
                    st.value
                };
                if next != st.value {
                    st.value = next;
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
                let st = &mut *(raw as *mut SliderCtrlState);
                if msg == WM_SETFOCUS {
                    st.focused = true;
                } else if msg == WM_KILLFOCUS {
                    st.focused = false;
                    st.dragging = false;
                } else if msg == WM_CAPTURECHANGED {
                    st.dragging = false;
                }
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}
