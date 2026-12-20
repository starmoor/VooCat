//! 设置面板的自绘背景（主窗左侧边栏 + 右侧分层容器底板）、焦点环更新、点击切换分页/聚焦输入框与 `WM_DPICHANGED` 重排逻辑。

use whisker_render::{
    frame::Frame,
    ui::{PanelSurface, controls::render_panel_bg},
};
use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, InvalidateRect, PAINTSTRUCT};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SetFocus, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetClientRect, SWP_NOACTIVATE, SWP_NOZORDER, SetWindowPos,
};

use crate::ui::{
    UiFonts, blit_frame, dpi_scale, invalidate_logical, outer_size_for_client, scale_dpi, theme,
};

use super::super::controls::{
    FontHandles, INPUT_FRAMES, apply_layout, input_frame_for_mode, page_cards, page_dividers,
    sync_page_visibility, visible_input_frame,
};
use super::super::sidebar::{SIDEBAR_W, hit_test, paint_sidebar_only};
use super::super::{CLIENT_H, CLIENT_W, WIN_EX_STYLE, WIN_STYLE, dlg_item, with_active};

/// 主窗口 `WM_PAINT`：仅绘制左侧导航边栏（右侧由 `right_pane` 容器独立绘制）。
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
            s.backdrop.is_acrylic(),
        )
    }) else {
        return;
    };
    let t = theme::current();
    let mut ps = PAINTSTRUCT::default();
    let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
    let mut rc = RECT::default();
    if !hdc.is_invalid() && unsafe { GetClientRect(hwnd, &mut rc).is_ok() } {
        let pw = rc.right.saturating_sub(rc.left).max(0) as u32;
        let ph = rc.bottom.saturating_sub(rc.top).max(0) as u32;
        let sw = (scale_dpi(SIDEBAR_W, dpi).max(0) as u32).min(pw);
        unsafe {
            paint_sidebar_only(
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
    unsafe {
        let _ = EndPaint(hwnd, &ps);
    }
}

/// 右侧容器 `WM_PAINT`：渲染整窗分组卡片/分隔线/输入外框后切片拷贝右侧 `[sw..full_w]` 到容器内。
pub(super) unsafe fn paint_right_pane(pane: HWND) {
    let Some((dpi, active_page, focused_id, rem_mode)) =
        with_active(|s| (s.dpi, s.active_page, s.focused_id, s.rem_mode))
    else {
        return;
    };
    let inputs: Vec<_> = INPUT_FRAMES
        .iter()
        .filter(|&&(id, _, owner)| visible_input_frame(id, owner, active_page, rem_mode))
        .map(|&(id, r, _)| input_frame_for_mode(id, r, rem_mode).to_input(focused_id == id))
        .collect();
    let t = theme::current();
    let surface = PanelSurface {
        bg: t.window_bg,
        cards: page_cards(active_page),
        dividers: page_dividers(active_page),
        inputs: &inputs,
    };
    let mut ps = PAINTSTRUCT::default();
    let hdc = unsafe { BeginPaint(pane, &mut ps) };
    let mut rc = RECT::default();
    if !hdc.is_invalid() && unsafe { GetClientRect(pane, &mut rc).is_ok() } {
        let rw = rc.right.saturating_sub(rc.left).max(0) as u32;
        let rh = rc.bottom.saturating_sub(rc.top).max(0) as u32;
        let sw = scale_dpi(SIDEBAR_W, dpi).max(0) as u32;
        let full_w = sw.saturating_add(rw);
        if rw > 0
            && rh > 0
            && let Some(full) = render_panel_bg(full_w, rh, dpi_scale(dpi), t, &surface)
        {
            let mut slice = Frame::empty(rw, rh);
            let fw = full.width as usize;
            let rwu = rw as usize;
            let swu = sw as usize;
            for y in 0..rh as usize {
                let src = (y * fw + swu) * 4;
                let dst = y * rwu * 4;
                slice.rgba[dst..dst + rwu * 4].copy_from_slice(&full.rgba[src..src + rwu * 4]);
            }
            unsafe { blit_frame(hdc, 0, 0, &slice) };
        }
    }
    unsafe {
        let _ = EndPaint(pane, &ps);
    }
}

pub(super) unsafe fn handle_dpi_changed(hwnd: HWND, wparam: WPARAM, lparam: LPARAM) {
    let new_dpi = (wparam.0 & 0xFFFF).max(96) as i32;
    let suggested = unsafe { *(lparam.0 as *const RECT) };
    let next_fonts = UiFonts::new(new_dpi);
    let handles = FontHandles {
        body: next_fonts.body,
        semibold: next_fonts.semibold,
        section: next_fonts.section,
        caption: next_fonts.caption,
    };
    let Some((old_fonts, rem_mode, pane)) = with_active(|s| {
        s.dpi = new_dpi;
        (
            std::mem::replace(&mut s.fonts, next_fonts),
            s.rem_mode,
            s.right_pane,
        )
    }) else {
        return;
    };
    // SAFETY: 新字体已存入 `DialogState`，所有子控件切换完成后再释放 `old_fonts`。
    unsafe { apply_layout(hwnd, new_dpi, handles, rem_mode) };
    drop(old_fonts);
    let (ow, oh) = outer_size_for_client(CLIENT_W, CLIENT_H, WIN_STYLE, WIN_EX_STYLE, new_dpi);
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            None,
            suggested.left,
            suggested.top,
            ow,
            oh,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
        let backdrop = theme::apply_sidebar_acrylic(hwnd, scale_dpi(SIDEBAR_W, new_dpi));
        with_active(|s| s.backdrop = backdrop);
        theme::apply_tree_control_themes(hwnd);
        let _ = InvalidateRect(Some(hwnd), None, false);
        if !pane.is_invalid() {
            let _ = InvalidateRect(Some(pane), None, false);
        }
    }
}

pub(super) fn update_focus_ring(hwnd: HWND, id: i32, gained: bool) {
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
        (prev != next).then_some((s.dpi, s.active_page, s.rem_mode, s.right_pane, prev, next))
    })
    .flatten();
    if let Some((dpi, active_page, rem_mode, pane, prev, next)) = changed {
        let target_hwnd = if pane.is_invalid() { hwnd } else { pane };
        let offset_x = if pane.is_invalid() { 0 } else { SIDEBAR_W };
        for target in [prev, next] {
            if let Some(&(_, base_r, owner)) =
                INPUT_FRAMES.iter().find(|&&(fid, _, _)| fid == target)
                && visible_input_frame(target, owner, active_page, rem_mode)
            {
                let r = input_frame_for_mode(target, base_r, rem_mode);
                unsafe {
                    invalidate_logical(
                        target_hwnd,
                        dpi,
                        r.x - offset_x - 4,
                        r.y - 4,
                        r.w + 8,
                        r.h + 8,
                    )
                };
            }
        }
    }
}

pub(super) unsafe fn handle_sidebar_hover(hwnd: HWND, lparam: LPARAM) {
    let px = (lparam.0 & 0xFFFF) as i16 as i32;
    let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
    let changed = with_active(|s| {
        let next = hit_test(px, py, s.dpi);
        if s.hovered_page != next {
            s.hovered_page = next;
            Some((s.dpi, next.is_some()))
        } else {
            None
        }
    })
    .flatten();
    if let Some((dpi, need_track)) = changed {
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
        unsafe { invalidate_logical(hwnd, dpi, 0, 0, SIDEBAR_W, CLIENT_H) };
    }
}

pub(super) unsafe fn handle_sidebar_leave(hwnd: HWND) {
    let changed = with_active(|s| {
        if s.hovered_page.take().is_some() {
            Some(s.dpi)
        } else {
            None
        }
    })
    .flatten();
    if let Some(dpi) = changed {
        unsafe { invalidate_logical(hwnd, dpi, 0, 0, SIDEBAR_W, CLIENT_H) };
    }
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
        return;
    }

    let Some((dpi, active_page, rem_mode)) = with_active(|s| (s.dpi, s.active_page, s.rem_mode))
    else {
        return;
    };
    for &(id, base_r, owner) in &INPUT_FRAMES {
        if !visible_input_frame(id, owner, active_page, rem_mode) {
            continue;
        }
        let r = input_frame_for_mode(id, base_r, rem_mode);
        if px >= scale_dpi(r.x, dpi)
            && px < scale_dpi(r.x + r.w, dpi)
            && py >= scale_dpi(r.y, dpi)
            && py < scale_dpi(r.y + r.h, dpi)
            && let Ok(ctrl) = unsafe { dlg_item(hwnd, id) }
        {
            unsafe {
                let _ = SetFocus(Some(ctrl));
            }
            break;
        }
    }
}
