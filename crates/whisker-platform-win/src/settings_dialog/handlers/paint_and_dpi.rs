//! 设置面板主窗口绘制（侧边栏 + 底栏）、焦点环局部刷新、滚轮拦截路由与 `WM_DPICHANGED` 重排。
//! 子模块导航：滚动子视口离屏缓存绘制与 Page 5 交互 `pane`。

use whisker_render::ui::{DividerSpec, PanelSurface, UiRect, controls::render_panel_bg};
use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, InvalidateRect, PAINTSTRUCT, ScreenToClient,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent};
use windows::Win32::UI::WindowsAndMessaging::{
    GetClientRect, IsWindowVisible, MSG, SWP_NOACTIVATE, SWP_NOZORDER, SetWindowPos,
};

use crate::ui::{
    UiFonts, blit_frame, dpi_scale, scale_dpi,
    scroll_pane::{cursor_in_window, handle_wheel_step},
    theme, work_area_for_point,
};

use super::super::controls::{
    FOOTER_H, FontHandles, HEADER_H, INPUT_FRAMES, PAGE_FOCUS_REM, apply_layout,
    input_frame_for_mode, sync_page_visibility, visible_input_frame,
};
use super::super::focus_rem::REM_CARD_LIST_SPEC;
use super::super::reminders::invalidate_rem_card_list;
use super::super::sidebar::{SIDEBAR_W, hit_test, paint_sidebar};
use super::super::{
    ID_INST_LIST, ID_MOD_LIST, ID_UPDATE_NOTES, get_ctrl, invalidate_page_rect, is_settings_window,
    outer_bounds, with_active,
};

mod pane;
pub(in crate::settings_dialog) use pane::pane_handler;

/// 绘制主窗口外框（左侧导航边栏 + 右侧顶栏/底栏底板与底栏分隔线）；右侧分页卡片由滚动视口独立缓存绘制。
pub(super) unsafe fn paint_dialog(hwnd: HWND) {
    let Some((dpi, active_page, hovered_page, fonts, acrylic)) = with_active(|s| {
        (
            s.dpi,
            s.active_page,
            s.hovered_page,
            FontHandles {
                body: s.fonts.body,
                semibold: s.fonts.semibold,
                section: s.fonts.section,
                caption: s.fonts.caption,
            },
            s.acrylic_enabled,
        )
    }) else {
        return;
    };
    let mut ps = PAINTSTRUCT::default();
    let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
    let mut rc = RECT::default();
    if !hdc.is_invalid() && unsafe { GetClientRect(hwnd, &mut rc).is_ok() } {
        let (pw, ph) = (
            rc.right.saturating_sub(rc.left).max(0) as u32,
            rc.bottom.saturating_sub(rc.top).max(0) as u32,
        );
        let scale = dpi_scale(dpi);
        let sw = (scale_dpi(SIDEBAR_W, dpi).max(0) as u32).min(pw);
        let sw_i = sw as i32;
        let t = theme::current();
        if ps.rcPaint.left < sw_i {
            unsafe {
                paint_sidebar(
                    hdc,
                    hwnd,
                    sw,
                    ph,
                    dpi,
                    t,
                    active_page,
                    hovered_page,
                    acrylic,
                    fonts,
                );
            }
        }
        let right_w = pw.saturating_sub(sw);
        if ps.rcPaint.right > sw_i && right_w > 0 && ph > 0 {
            let right_w_log = right_w as f32 / scale;
            let client_h_log = ph as f32 / scale;
            let footer_div = [DividerSpec {
                x0: 0.0,
                x1: right_w_log,
                y: (client_h_log - FOOTER_H as f32).max(HEADER_H as f32),
            }];
            let surface = PanelSurface {
                bg: t.window_bg,
                cards: &[],
                dividers: &footer_div,
                inputs: &[],
            };
            if let Some(right_frame) = render_panel_bg(right_w, ph, scale, t, &surface) {
                unsafe { blit_frame(hdc, sw_i, 0, &right_frame) };
            }
        }
    }
    unsafe {
        let _ = EndPaint(hwnd, &ps);
    }
}

pub(super) unsafe fn handle_dpi_changed(hwnd: HWND, wparam: WPARAM, lparam: LPARAM) {
    let new_dpi = (wparam.0 & 0xFFFF).max(96) as i32;
    let suggested = unsafe { *(lparam.0 as *const RECT) };
    let work = work_area_for_point(suggested.left, suggested.top);
    let (outer_w, default_h, min_outer_h, max_outer_h) = outer_bounds(new_dpi, work);
    let suggested_h = suggested.bottom.saturating_sub(suggested.top);
    let target_h = if suggested_h >= min_outer_h {
        suggested_h.min(max_outer_h)
    } else {
        default_h
    };
    let next_fonts = UiFonts::new(new_dpi);
    let handles = FontHandles {
        body: next_fonts.body,
        semibold: next_fonts.semibold,
        section: next_fonts.section,
        caption: next_fonts.caption,
    };
    let Some((old_fonts, rem_mode)) = with_active(|s| {
        s.dpi = new_dpi;
        s.outer_w = outer_w;
        s.min_outer_h = min_outer_h;
        s.max_outer_h = max_outer_h;
        (std::mem::replace(&mut s.fonts, next_fonts), s.rem_mode)
    }) else {
        return;
    };
    unsafe { apply_layout(hwnd, new_dpi, handles, rem_mode) };
    drop(old_fonts);
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            None,
            suggested.left,
            suggested.top,
            outer_w,
            target_h,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
        let acrylic = theme::apply_sidebar_acrylic(hwnd, scale_dpi(SIDEBAR_W, new_dpi));
        with_active(|s| s.acrylic_enabled = acrylic);
        theme::apply_tree_control_themes(hwnd);
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
}

pub(super) fn update_focus_ring(_hwnd: HWND, id: i32, gained: bool) {
    let changed = with_active(|s| {
        let prev = s.focused_id;
        let next = if gained {
            id
        } else if prev == id {
            0
        } else {
            prev
        };
        s.focused_id = next;
        (prev != next).then_some((s.dpi, s.active_page, s.rem_mode, prev, next))
    })
    .flatten();
    if let Some((dpi, active_page, rem_mode, prev, next)) = changed {
        for target in [prev, next] {
            if let Some(&(_, base_r, owner)) =
                INPUT_FRAMES.iter().find(|&&(fid, _, _)| fid == target)
                && visible_input_frame(target, owner, active_page, rem_mode)
            {
                let r = input_frame_for_mode(target, base_r, rem_mode);
                unsafe { invalidate_page_rect(dpi, r.x - 4, r.y - 4, r.w + 8, r.h + 8) };
            }
        }
    }
}

pub(super) unsafe fn invalidate_ui_rect(dpi: i32, r: UiRect) {
    unsafe {
        invalidate_page_rect(
            dpi,
            r.x.floor() as i32,
            r.y.floor() as i32,
            r.w.ceil() as i32,
            r.h.ceil() as i32,
        );
    }
}

pub(super) unsafe fn handle_sidebar_hover(hwnd: HWND, lparam: LPARAM) {
    let px = (lparam.0 & 0xFFFF) as i16 as i32;
    let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
    let update = with_active(|s| {
        let next_page = hit_test(px, py, s.dpi);
        let changed = s.hovered_page != next_page;
        s.hovered_page = next_page;
        changed.then_some((s.dpi, next_page.is_some()))
    })
    .flatten();
    if let Some((dpi, need_track)) = update {
        if need_track {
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
        invalidate_sidebar(hwnd, dpi);
    }
}

pub(super) unsafe fn handle_sidebar_leave(hwnd: HWND) {
    if let Some(dpi) = with_active(|s| s.hovered_page.take().is_some().then_some(s.dpi)).flatten() {
        invalidate_sidebar(hwnd, dpi);
    }
}

fn invalidate_sidebar(hwnd: HWND, dpi: i32) {
    let mut rc = RECT::default();
    let h_px = if unsafe { GetClientRect(hwnd, &mut rc).is_ok() } {
        rc.bottom.saturating_sub(rc.top)
    } else {
        scale_dpi(super::super::CLIENT_H, dpi)
    };
    let side_rc = RECT {
        left: 0,
        top: 0,
        right: scale_dpi(SIDEBAR_W, dpi),
        bottom: h_px,
    };
    unsafe {
        let _ = InvalidateRect(Some(hwnd), Some(&side_rc), false);
    }
}

/// 在主消息泵分发前按光标命中路由设置窗口滚轮：悬停在内嵌列表/日志框时交给子控件，否则优先滚提醒列表或外层滚动视口。
pub(in crate::settings_dialog) unsafe fn intercept_wheel(host: HWND, msg: &mut MSG) -> bool {
    if !is_settings_window(msg.hwnd) {
        return false;
    }
    let Some(pane) = with_active(|s| s.scroll_pane) else {
        return false;
    };
    if pane.is_invalid() || !cursor_in_window(pane, msg.lParam) {
        return false;
    }
    for id in [ID_UPDATE_NOTES, ID_MOD_LIST, ID_INST_LIST] {
        if let Some(ctrl) = unsafe { get_ctrl(host, id) }
            && unsafe { IsWindowVisible(ctrl).as_bool() }
            && cursor_in_window(ctrl, msg.lParam)
        {
            msg.hwnd = ctrl;
            return false;
        }
    }
    unsafe { handle_mouse_wheel(host, msg.wParam, msg.lParam) }
}

pub(super) unsafe fn handle_mouse_wheel(hwnd: HWND, wparam: WPARAM, lparam: LPARAM) -> bool {
    let Some((pane, dpi, active_page, mut scroll)) =
        with_active(|s| (s.scroll_pane, s.dpi, s.active_page, s.scroll))
    else {
        return false;
    };
    if pane.is_invalid() {
        return false;
    }
    if active_page == PAGE_FOCUS_REM {
        let mut pt = POINT {
            x: (lparam.0 & 0xFFFF) as i16 as i32,
            y: ((lparam.0 >> 16) & 0xFFFF) as i16 as i32,
        };
        if unsafe { ScreenToClient(pane, &mut pt).as_bool() } {
            let scale = dpi_scale(dpi);
            let lx = pt.x as f32 / scale + SIDEBAR_W as f32;
            let ly = (pt.y + scroll.scroll_pos) as f32 / scale + HEADER_H as f32;
            let r = REM_CARD_LIST_SPEC.rect;
            if lx >= r.x && lx < r.right() && ly >= r.y && ly < r.bottom() {
                let delta = ((wparam.0 >> 16) & 0xFFFF) as i16 as f32;
                let moved = with_active(|s| {
                    let prev = s.rem_card_state.scroll_y;
                    s.rem_card_state.scroll_y -= delta * 0.25;
                    s.rem_card_state
                        .clamp_scroll(&REM_CARD_LIST_SPEC, s.reminders.len());
                    (s.rem_card_state.scroll_y - prev).abs() > 0.1
                })
                .unwrap_or(false);
                if moved {
                    unsafe { invalidate_rem_card_list(hwnd, dpi) };
                    return true;
                }
            }
        }
    }
    let consumed = unsafe { handle_wheel_step(pane, &mut scroll, dpi, wparam) };
    with_active(|s| s.scroll = scroll);
    consumed
}

pub(super) unsafe fn handle_left_click(hwnd: HWND, lparam: LPARAM) {
    let px = (lparam.0 & 0xFFFF) as i16 as i32;
    let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
    let switch = with_active(|s| {
        let target = hit_test(px, py, s.dpi)?;
        if target != s.active_page {
            s.active_page = target;
            s.focused_id = 0;
            Some((target, s.rem_mode))
        } else {
            None
        }
    })
    .flatten();
    if let Some((page, rem_mode)) = switch {
        unsafe { sync_page_visibility(hwnd, page, rem_mode) };
    }
}
