//! 自定义分段控件的 GDI 像素帧绘制、命中索引计算与父窗口变更通知。

use whisker_render::{
    frame::Frame,
    ui::{
        colorref,
        controls::{SegmentedState, render_segmented_frame},
    },
};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, DT_CENTER, DT_END_ELLIPSIS, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, DrawTextW,
    EndPaint, HGDIOBJ, PAINTSTRUCT, SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
};
use windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;
use windows::Win32::UI::WindowsAndMessaging::{
    CBN_SELCHANGE, GetClientRect, GetDlgCtrlID, GetParent, SendMessageW, WM_COMMAND,
};

use super::super::{
    CompositedLabel, blit_frame, dpi_scale, paint_composited_frame, scale_dpi, theme,
    widgets::composite_premul_over,
};
use super::SegState;

pub(super) fn hit_index(x: i32, width: i32, scale: f32, count: usize) -> Option<usize> {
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

pub(super) unsafe fn notify_change(hwnd: HWND) {
    let Ok(parent) = (unsafe { GetParent(hwnd) }) else {
        return;
    };
    let id = unsafe { GetDlgCtrlID(hwnd) } as usize & 0xFFFF;
    let wp = WPARAM(((CBN_SELCHANGE as usize) << 16) | id);
    unsafe {
        SendMessageW(parent, WM_COMMAND, Some(wp), Some(LPARAM(hwnd.0 as isize)));
    }
}

pub(super) unsafe fn paint(hwnd: HWND, st: &SegState) {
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
            let pad = 2.5 * scale;
            let inner_w = (pw as f32 - pad * 2.0).max(1.0);
            let seg_w = inner_w / count as f32;
            let fg = if disabled {
                t.text_disabled
            } else {
                t.text_primary
            };
            let text_flags =
                (DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS).0;
            if st.acrylic
                && let Some(frame) =
                    render_segmented_frame(pw, ph, scale, [0, 0, 0, 0], t, render_state)
            {
                let labels: Vec<CompositedLabel<'_>> = st
                    .labels
                    .iter()
                    .enumerate()
                    .map(|(i, label)| {
                        let font = if i == render_state.selected {
                            st.font_selected
                        } else {
                            st.font_normal
                        };
                        let seg_rc = RECT {
                            left: (pad + seg_w * i as f32).round() as i32 + scale_dpi(4, st.dpi),
                            top: 0,
                            right: (pad + seg_w * (i + 1) as f32).round() as i32
                                - scale_dpi(4, st.dpi),
                            bottom: ph as i32,
                        };
                        CompositedLabel {
                            rect: seg_rc,
                            font,
                            color: fg,
                            text: label.as_str(),
                            flags: text_flags,
                        }
                    })
                    .collect();
                if unsafe { paint_composited_frame(hwnd, hdc, &frame, &labels) } {
                    unsafe {
                        let _ = EndPaint(hwnd, &ps);
                    }
                    return;
                }
            }
            let frame = if let Some(slice) = st
                .backdrop_slice
                .as_ref()
                .filter(|s| s.width == pw && s.height == ph)
            {
                let mut dst = Frame {
                    width: slice.width,
                    height: slice.height,
                    rgba: slice.rgba.clone(),
                };
                if let Some(fg_frame) =
                    render_segmented_frame(pw, ph, scale, [0, 0, 0, 0], t, render_state)
                {
                    composite_premul_over(&mut dst, &fg_frame);
                }
                Some(dst)
            } else {
                render_segmented_frame(pw, ph, scale, st.bg.color(t), t, render_state)
            };
            if let Some(frame) = frame {
                unsafe { blit_frame(hdc, 0, 0, &frame) };
            }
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
