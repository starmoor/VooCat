//! 系统托盘悬停非模态「猫咪状态」浮卡：不抢焦点贴齐托盘图标上方，光标移出图标与浮卡（含中间走廊）后自动收起。

use std::cell::RefCell;

use whisker_platform::cat_attributes::CatAttributesView;
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{HBRUSH, InvalidateRect};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW, DestroyWindow, GetCursorPos,
    GetWindowRect, HTCLIENT, KillTimer, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOSIZE,
    SWP_NOZORDER, SetTimer, SetWindowPos, ShowWindow, WM_CLOSE, WM_DESTROY, WM_DPICHANGED,
    WM_ERASEBKGND, WM_NCHITTEST, WM_PAINT, WM_SETTINGCHANGE, WM_TIMER, WS_EX_NOACTIVATE,
};
use windows::core::PCWSTR;

use crate::{
    to_wide,
    ui::{
        UiFonts, cursor_dpi_and_work,
        floating_shell::{SHELL_EX_STYLE, SHELL_STYLE, apply_shell_chrome},
        init_common_controls, outer_size_for_client, scale_dpi, theme,
    },
};

use super::layout::{CLIENT_H, CLIENT_W};
use super::paint::paint_card;

const HOVER_CLASS: &str = "VooCatCatStatusHoverCard";
const HOVER_TIMER_ID: usize = 0x5643;
const HOVER_POLL_MS: u32 = 80;
const OUTSIDE_TICKS_TO_HIDE: u8 = 2;

struct HoverState {
    hwnd: HWND,
    dpi: i32,
    fonts: UiFonts,
    acrylic: bool,
    anchor: RECT,
    outside_ticks: u8,
    view: CatAttributesView,
}

thread_local! {
    static HOVER: RefCell<Option<HoverState>> = const { RefCell::new(None) };
}

fn with_hover<R>(f: impl FnOnce(&mut HoverState) -> R) -> Option<R> {
    HOVER
        .try_with(|slot| {
            slot.try_borrow_mut()
                .ok()
                .and_then(|mut g| g.as_mut().map(f))
        })
        .ok()
        .flatten()
}

pub(crate) fn is_open() -> bool {
    HOVER
        .try_with(|slot| slot.borrow().is_some())
        .unwrap_or(false)
}

fn resolve_anchor(anchor: Option<RECT>, dpi: i32) -> RECT {
    if let Some(rc) = anchor
        && rc.right > rc.left
        && rc.bottom > rc.top
    {
        return rc;
    }
    let mut pt = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut pt);
    }
    let half = scale_dpi(14, dpi);
    RECT {
        left: pt.x - half,
        top: pt.y - half,
        right: pt.x + half,
        bottom: pt.y + half,
    }
}

fn place_for_tray(anchor: RECT, w: i32, h: i32, work: RECT, dpi: i32) -> (i32, i32) {
    let gap = scale_dpi(8, dpi);
    let edge = scale_dpi(8, dpi);
    let cx = (anchor.left + anchor.right) / 2;
    let max_x = (work.right - edge - w).max(work.left + edge);
    let x = (cx - w / 2).clamp(work.left + edge, max_x);

    let max_y = (work.bottom - edge - h).max(work.top + edge);
    let above_y = anchor.top - gap - h;
    let y = if above_y >= work.top + edge {
        above_y.min(max_y)
    } else {
        (anchor.bottom + gap).clamp(work.top + edge, max_y)
    };
    (x, y)
}

fn point_in_inflated(pt: POINT, rc: RECT, pad: i32) -> bool {
    pt.x >= rc.left - pad
        && pt.x <= rc.right + pad
        && pt.y >= rc.top - pad
        && pt.y <= rc.bottom + pad
}

fn cursor_within_hover_zone(pt: POINT, anchor: RECT, card: RECT, dpi: i32) -> bool {
    let pad = scale_dpi(8, dpi);
    if point_in_inflated(pt, anchor, pad) || point_in_inflated(pt, card, pad) {
        return true;
    }
    let corridor_l = card.left.min(anchor.left) - pad;
    let corridor_r = card.right.max(anchor.right) + pad;
    let corridor_t = card.bottom.min(anchor.top) - pad;
    let corridor_b = card.top.max(anchor.bottom) + pad;
    pt.x >= corridor_l && pt.x <= corridor_r && pt.y >= corridor_t && pt.y <= corridor_b
}

/// 在系统托盘图标上方弹出或原地刷新非模态迷你状态浮卡。
pub(crate) fn show_or_update(view: &CatAttributesView, anchor: Option<RECT>) {
    let (dpi, work) = cursor_dpi_and_work();
    let anchor_rc = resolve_anchor(anchor, dpi);
    let ex_style = SHELL_EX_STYLE | WS_EX_NOACTIVATE;
    let (width, height) = outer_size_for_client(CLIENT_W, CLIENT_H, SHELL_STYLE, ex_style, dpi);
    let (x, y) = place_for_tray(anchor_rc, width, height, work, dpi);

    if let Some(hwnd) = with_hover(|s| {
        s.view = view.clone();
        s.anchor = anchor_rc;
        s.outside_ticks = 0;
        s.hwnd
    }) {
        unsafe {
            let _ = SetWindowPos(
                hwnd,
                None,
                x,
                y,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
            let _ = InvalidateRect(Some(hwnd), None, false);
        }
        return;
    }

    init_common_controls();
    let class = to_wide(HOVER_CLASS);
    let title = to_wide("猫咪状态");
    unsafe {
        let Ok(instance) = GetModuleHandleW(None) else {
            return;
        };
        if crate::register_window_class(
            PCWSTR(class.as_ptr()),
            HINSTANCE(instance.0),
            CS_HREDRAW | CS_VREDRAW,
            Some(hover_wnd_proc),
            HBRUSH::default(),
        )
        .is_err()
        {
            return;
        }
        HOVER.with(|slot| {
            *slot.borrow_mut() = Some(HoverState {
                hwnd: HWND::default(),
                dpi,
                fonts: UiFonts::new(dpi),
                acrylic: false,
                anchor: anchor_rc,
                outside_ticks: 0,
                view: view.clone(),
            });
        });
        let Ok(hwnd) = CreateWindowExW(
            ex_style,
            PCWSTR(class.as_ptr()),
            PCWSTR(title.as_ptr()),
            SHELL_STYLE,
            x,
            y,
            width,
            height,
            None,
            None,
            Some(HINSTANCE(instance.0)),
            None,
        ) else {
            HOVER.with(|slot| *slot.borrow_mut() = None);
            return;
        };
        let acrylic = apply_shell_chrome(hwnd, CLIENT_W, CLIENT_H, dpi);
        with_hover(|s| {
            s.hwnd = hwnd;
            s.acrylic = acrylic;
        });
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        let _ = SetTimer(Some(hwnd), HOVER_TIMER_ID, HOVER_POLL_MS, None);
    }
}

/// 响应全局主题或字体切换，热刷新当前已展开的托盘悬停浮卡外观。
pub(crate) fn refresh_appearance(font_changed: bool) {
    let info = with_hover(|s| {
        let old = if font_changed {
            Some(std::mem::replace(&mut s.fonts, UiFonts::new(s.dpi)))
        } else {
            None
        };
        (s.hwnd, s.dpi, old)
    });
    if let Some((hwnd, dpi, old_fonts)) = info
        && !hwnd.is_invalid()
    {
        unsafe {
            let acrylic = apply_shell_chrome(hwnd, CLIENT_W, CLIENT_H, dpi);
            with_hover(|s| s.acrylic = acrylic);
            let _ = InvalidateRect(Some(hwnd), None, false);
        }
        drop(old_fonts);
    }
}

/// 立即关闭托盘悬停状态浮卡（未显示时为空操作）。
pub(crate) fn hide() {
    let hwnd = HOVER
        .try_with(|slot| slot.borrow().as_ref().map(|s| s.hwnd))
        .ok()
        .flatten();
    if let Some(hwnd) = hwnd
        && !hwnd.is_invalid()
    {
        unsafe {
            let _ = KillTimer(Some(hwnd), HOVER_TIMER_ID);
            let _ = DestroyWindow(hwnd);
        }
    }
    let _ = HOVER.try_with(|slot| *slot.borrow_mut() = None);
}

unsafe extern "system" fn hover_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_NCHITTEST => LRESULT(HTCLIENT as isize),
        WM_TIMER if wparam.0 == HOVER_TIMER_ID => {
            let mut pt = POINT::default();
            let mut card_rc = RECT::default();
            let valid = unsafe {
                GetCursorPos(&mut pt).is_ok() && GetWindowRect(hwnd, &mut card_rc).is_ok()
            };
            let should_hide = if valid {
                with_hover(|s| {
                    if cursor_within_hover_zone(pt, s.anchor, card_rc, s.dpi) {
                        s.outside_ticks = 0;
                        false
                    } else {
                        s.outside_ticks = s.outside_ticks.saturating_add(1);
                        s.outside_ticks >= OUTSIDE_TICKS_TO_HIDE
                    }
                })
                .unwrap_or(true)
            } else {
                true
            };
            if should_hide {
                hide();
            }
            LRESULT(0)
        }
        WM_PAINT => {
            with_hover(|s| unsafe {
                paint_card(hwnd, s.dpi, s.acrylic, &s.fonts, &s.view);
            });
            LRESULT(0)
        }
        WM_DPICHANGED if lparam.0 != 0 => {
            let new_dpi = ((wparam.0 & 0xFFFF) as i32).max(96);
            let s_rc = unsafe { &*(lparam.0 as *const RECT) };
            let old_fonts = with_hover(|s| {
                s.dpi = new_dpi;
                std::mem::replace(&mut s.fonts, UiFonts::new(new_dpi))
            });
            unsafe {
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    s_rc.left,
                    s_rc.top,
                    s_rc.right - s_rc.left,
                    s_rc.bottom - s_rc.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
                drop(old_fonts);
                let acrylic = apply_shell_chrome(hwnd, CLIENT_W, CLIENT_H, new_dpi);
                with_hover(|s| s.acrylic = acrylic);
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            LRESULT(0)
        }
        WM_SETTINGCHANGE if theme::is_immersive_color_change(lparam) => {
            theme::sync_system_theme();
            let dpi = with_hover(|s| s.dpi).unwrap_or(96);
            unsafe {
                let acrylic = apply_shell_chrome(hwnd, CLIENT_W, CLIENT_H, dpi);
                with_hover(|s| s.acrylic = acrylic);
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            hide();
            LRESULT(0)
        }
        WM_DESTROY => {
            unsafe {
                let _ = KillTimer(Some(hwnd), HOVER_TIMER_ID);
            }
            let _ = HOVER.try_with(|slot| *slot.borrow_mut() = None);
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }))
    .unwrap_or_else(|_| unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) })
}
