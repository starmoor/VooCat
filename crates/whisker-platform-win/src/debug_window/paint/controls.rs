//! 调试窗口的宿主底栏与日志框绘制、自绘控件分发、控件着色与主题热更新。

use whisker_render::ui::{
    DividerSpec, InputSpec, PanelSurface, colorref, controls::render_panel_bg,
};
use windows::Win32::Foundation::{COLORREF, HWND, LRESULT, RECT};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, HDC, OPAQUE, PAINTSTRUCT, RDW_ALLCHILDREN, RDW_ERASE, RDW_FRAME,
    RDW_INVALIDATE, RedrawWindow, SetBkColor, SetBkMode, SetTextColor,
};
use windows::Win32::UI::Controls::DRAWITEMSTRUCT;
use windows::Win32::UI::WindowsAndMessaging::{
    GetClientRect, GetDlgCtrlID, WM_CTLCOLORBTN, WM_CTLCOLOREDIT, WM_CTLCOLORLISTBOX,
    WM_CTLCOLORSTATIC,
};

use crate::ui::{
    SurfaceRole, UiBrushes, UiFonts, apply_fonts_to_tree, blit_frame, ctlcolor_btn, ctlcolor_edit,
    ctlcolor_listbox, ctlcolor_static, dpi_scale, theme, widgets,
};

use super::super::{
    DEBUG_WIN, FOOTER_H_LOGICAL, ID_FEEDBACK, ID_HINT, ID_LEGEND, ID_LOG_EDIT, ID_LOG_HDR,
    ID_OV_EDIT_BASE, LOG_H_LOGICAL, NUM_OVERRIDE,
    bio_card::{ID_BIO_AUDIT_EDIT, ID_BIO_BANNER},
};

/// 绘制主窗口固定日志区与底栏背景（顶部分隔线 + 日志圆角描边框 + 底栏分隔线）。
pub(in crate::debug_window) unsafe fn paint_host(host: HWND) {
    let mut ps = PAINTSTRUCT::default();
    let hdc = unsafe { BeginPaint(host, &mut ps) };
    if hdc.is_invalid() {
        unsafe {
            let _ = EndPaint(host, &ps);
        }
        return;
    }
    let state = DEBUG_WIN
        .try_with(|s| {
            let g = s.try_borrow().ok()?;
            let w = g.as_ref()?;
            Some((w.dpi, w.focused_id))
        })
        .ok()
        .flatten();
    if let Some((dpi, focused_id)) = state {
        let mut rc = RECT::default();
        if unsafe { GetClientRect(host, &mut rc).is_ok() } {
            let pw = rc.right.saturating_sub(rc.left).max(0) as u32;
            let ph = rc.bottom.saturating_sub(rc.top).max(0) as u32;
            let scale = dpi_scale(dpi);
            let cw = pw as f32 / scale;
            let ch = ph as f32 / scale;
            let pane_h = (ch - (FOOTER_H_LOGICAL + LOG_H_LOGICAL) as f32).max(1.0);
            let footer_y = pane_h + LOG_H_LOGICAL as f32;
            let log_y = pane_h + 31.0;
            let log_h = (footer_y - log_y - 6.0).max(24.0);
            let dividers = [
                DividerSpec {
                    x0: 0.0,
                    x1: cw,
                    y: pane_h,
                },
                DividerSpec {
                    x0: 12.0,
                    x1: (cw - 12.0).max(12.0),
                    y: footer_y,
                },
            ];
            let inputs = [InputSpec::new(
                12.0,
                log_y,
                (cw - 24.0).max(80.0),
                log_h,
                focused_id == ID_LOG_EDIT,
                true,
            )];
            let t = theme::current();
            let surface = PanelSurface {
                bg: t.window_bg,
                cards: &[],
                dividers: &dividers,
                inputs: &inputs,
            };
            if let Some(frame) = render_panel_bg(pw, ph, scale, t, &surface) {
                unsafe { blit_frame(hdc, 0, 0, &frame) };
            }
        }
    }
    unsafe {
        let _ = EndPaint(host, &ps);
    }
}

/// 转发 `WM_DRAWITEM` 给共享自绘控件渲染器。
pub(in crate::debug_window) unsafe fn handle_draw_item(lparam: isize) -> Option<LRESULT> {
    if lparam == 0 {
        return None;
    }
    let dpi = DEBUG_WIN
        .try_with(|s| s.try_borrow().ok()?.as_ref().map(|w| w.dpi))
        .ok()
        .flatten()
        .unwrap_or(96);
    let dis = unsafe { &*(lparam as *const DRAWITEMSTRUCT) };
    unsafe { widgets::draw_owner_item(dis, dpi) }.then_some(LRESULT(1))
}

fn with_brushes<R>(f: impl FnOnce(&UiBrushes) -> R) -> Option<R> {
    DEBUG_WIN
        .try_with(|s| s.try_borrow().ok()?.as_ref().map(|w| f(&w.brushes)))
        .ok()
        .flatten()
}

/// 统一处理 `WM_CTLCOLORSTATIC`、`WM_CTLCOLOREDIT`、`WM_CTLCOLORLISTBOX` 与 `WM_CTLCOLORBTN`。
pub(in crate::debug_window) unsafe fn handle_ctlcolor(
    msg: u32,
    wparam: usize,
    lparam: isize,
    on_pane: bool,
) -> Option<LRESULT> {
    let hdc = HDC(wparam as *mut core::ffi::c_void);
    let ctrl = HWND(lparam as *mut core::ffi::c_void);
    match msg {
        WM_CTLCOLORSTATIC => unsafe { handle_ctlcolor_static(hdc, ctrl, on_pane) },
        WM_CTLCOLOREDIT => with_brushes(|b| unsafe { ctlcolor_edit(hdc, ctrl, b) }),
        WM_CTLCOLORLISTBOX => with_brushes(|b| unsafe { ctlcolor_listbox(hdc, b) }),
        WM_CTLCOLORBTN => {
            let fallback = if on_pane {
                SurfaceRole::Card
            } else {
                SurfaceRole::Window
            };
            with_brushes(|b| unsafe { ctlcolor_btn(ctrl, b, fallback) })
        }
        _ => None,
    }
}

unsafe fn handle_ctlcolor_static(hdc: HDC, ctrl: HWND, on_pane: bool) -> Option<LRESULT> {
    let id = unsafe { GetDlgCtrlID(ctrl) };
    let t = theme::current();
    with_brushes(|b| {
        if id == ID_LOG_EDIT || id == ID_BIO_AUDIT_EDIT {
            unsafe {
                SetTextColor(hdc, COLORREF(colorref(t.text_primary)));
                SetBkColor(hdc, COLORREF(colorref(t.input_bg)));
                SetBkMode(hdc, OPAQUE);
            }
            return LRESULT(b.input_bg.0 as isize);
        }
        if (ID_OV_EDIT_BASE..ID_OV_EDIT_BASE + NUM_OVERRIDE as i32).contains(&id) {
            unsafe {
                SetTextColor(hdc, COLORREF(colorref(t.text_disabled)));
                SetBkColor(hdc, COLORREF(colorref(t.input_disabled_bg)));
                SetBkMode(hdc, OPAQUE);
            }
            return LRESULT(b.input_disabled_bg.0 as isize);
        }
        let (fg, bg, br) = if id == ID_LOG_HDR || id == ID_FEEDBACK {
            (t.text_secondary, t.window_bg, b.window_bg)
        } else if id == ID_BIO_BANNER {
            let overridden = DEBUG_WIN
                .try_with(|s| {
                    s.try_borrow()
                        .ok()?
                        .as_ref()?
                        .snapshot
                        .as_ref()
                        .map(|snap| {
                            snap.bio.override_banner.is_some() || snap.bio.tuning.is_overridden()
                        })
                })
                .ok()
                .flatten()
                .unwrap_or(false);
            let fg = if overridden {
                t.destructive
            } else {
                t.text_secondary
            };
            (fg, t.card_bg, b.card_bg)
        } else if id == ID_HINT || id == ID_LEGEND {
            (t.text_secondary, t.card_bg, b.card_bg)
        } else if on_pane {
            (t.text_primary, t.card_bg, b.card_bg)
        } else {
            (t.text_primary, t.window_bg, b.window_bg)
        };
        unsafe { ctlcolor_static(hdc, fg, bg, br) }
    })
}

/// 系统主题或 UI 字体切换时热更新调试窗口（重建画刷、可选替换字体并刷新滚动视口）。
pub(crate) fn refresh_appearance(font_changed: bool) {
    let ctx = DEBUG_WIN
        .try_with(|s| {
            let mut g = s.try_borrow_mut().ok()?;
            let w = g.as_mut()?;
            if w.hwnd.is_invalid() {
                return None;
            }
            w.brushes = UiBrushes::new();
            w.pane_cache = None;
            let swap = font_changed.then(|| {
                let old_h = w.fonts.handles();
                let next = UiFonts::new(w.dpi);
                let new_h = next.handles();
                (std::mem::replace(&mut w.fonts, next), old_h, new_h)
            });
            Some((w.hwnd, w.ctrls.scroll_pane, w.dpi, swap))
        })
        .ok()
        .flatten();
    let Some((hwnd, scroll_pane, dpi, swap)) = ctx else {
        return;
    };
    // SAFETY: 借用已释放，句柄为当前 UI 线程调试窗口与滚动视口。
    unsafe {
        if let Some((old_fonts, old_h, new_h)) = swap {
            apply_fonts_to_tree(hwnd, old_h, new_h, dpi);
            drop(old_fonts);
        }
        theme::apply_tree_control_themes(hwnd);
        theme::redraw_window_tree(hwnd);
        if !scroll_pane.is_invalid() {
            let _ = RedrawWindow(
                Some(scroll_pane),
                None,
                None,
                RDW_INVALIDATE | RDW_ERASE | RDW_FRAME | RDW_ALLCHILDREN,
            );
        }
    }
}
