//! 设置面板子控件 `WM_DPICHANGED`/`WM_SIZE` 重排逻辑、滚动视口同步与 7 分页显隐切换。
//! 子模块导航：7 分页控件几何重排声明表 `table`、布局一致性单元测试 `tests`。

mod table;

use windows::Win32::Graphics::Gdi::InvalidateRect;
use windows::Win32::UI::WindowsAndMessaging::{
    MoveWindow, SW_HIDE, SW_SHOW, SetWindowTextW, ShowWindow,
};
use windows::core::PCWSTR;

use crate::{
    to_wide,
    ui::{
        dropdown, move_child, scale_dpi,
        scroll_pane::{client_size, scroll_to, sync_scroll_bar},
        segmented, set_child_font, slider,
    },
};

use super::super::sidebar::{PAGE_TITLES, SIDEBAR_W};
use super::super::*;
use super::{FOOTER_H, FontHandles, HEADER_H, page_content_height, rem_at_frame};
use table::{
    FontSlot::{Body, Caption, Combo, Section, Segmented, Semibold, Slider},
    LAYOUT_TABLE, PageScope,
};

fn control_visible(id: i32, scope: PageScope, active_page: usize, rem_mode: usize) -> bool {
    match scope {
        PageScope::Common => true,
        PageScope::Page(p) if p != active_page => false,
        PageScope::Page(_) => match id {
            ID_UNIT_EVERY | ID_UNIT_MIN | ID_REM_EVERY | ID_REM_WINDOW => rem_mode == 0,
            ID_REM_AT => rem_mode != 0,
            _ => true,
        },
    }
}

/// 根据当前主窗口客户区高度重排右侧滚动视口与固定底栏按钮，并同步滚动条范围。
pub(in crate::settings_dialog) unsafe fn sync_host_layout(hwnd: HWND) {
    let Some((pane, dpi, active_page, mut scroll_state)) =
        with_active(|s| (s.scroll_pane, s.dpi, s.active_page, s.scroll))
    else {
        return;
    };
    let (client_w, client_h) = unsafe { client_size(hwnd) };
    let sidebar_px = scale_dpi(SIDEBAR_W, dpi);
    let header_px = scale_dpi(HEADER_H, dpi);
    let footer_px = scale_dpi(FOOTER_H, dpi);
    let pane_w = (client_w - sidebar_px).max(1);
    let pane_h = (client_h - header_px - footer_px).max(1);
    let content_h = scale_dpi(page_content_height(active_page), dpi).max(1);

    unsafe {
        if !pane.is_invalid() {
            let _ = MoveWindow(pane, sidebar_px, header_px, pane_w, pane_h, true);
            sync_scroll_bar(pane, &mut scroll_state, content_h, true);
        }
        let btn_h = scale_dpi(28, dpi);
        let btn_y = (client_h - footer_px) + (footer_px - btn_h) / 2;
        let btn_w = scale_dpi(82, dpi);
        for (id, x_log) in [(ID_CANCEL, 584), (ID_SAVE, 678)] {
            if let Some(ctrl) = get_ctrl(hwnd, id) {
                let _ = MoveWindow(ctrl, scale_dpi(x_log, dpi), btn_y, btn_w, btn_h, true);
            }
        }
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
    with_active(|s| {
        s.scroll = scroll_state;
    });
}

/// 切换左侧导航分页时先把滚动位置归零，再同步显隐全部子控件、更新标题与滚动条范围。
pub(in crate::settings_dialog) unsafe fn sync_page_visibility(
    hwnd: HWND,
    active_page: usize,
    rem_mode: usize,
) {
    if let Some((pane, dpi, mut scroll_state)) = with_active(|s| (s.scroll_pane, s.dpi, s.scroll)) {
        if !pane.is_invalid() && scroll_state.scroll_pos != 0 {
            unsafe { scroll_to(pane, &mut scroll_state, 0) };
        }
        scroll_state.reset_wheel();
        let content_h = scale_dpi(page_content_height(active_page), dpi).max(1);
        unsafe { sync_scroll_bar(pane, &mut scroll_state, content_h, false) };
        with_active(|s| {
            s.scroll = scroll_state;
            s.pane_cache = None;
        });
    }
    let title = PAGE_TITLES
        .get(active_page)
        .copied()
        .unwrap_or(PAGE_TITLES[0]);
    if let Some(title_ctrl) = unsafe { get_ctrl(hwnd, ID_PAGE_TITLE) } {
        let wide = to_wide(title);
        unsafe {
            let _ = SetWindowTextW(title_ctrl, PCWSTR(wide.as_ptr()));
            let _ = InvalidateRect(Some(title_ctrl), None, true);
        }
    }
    for &(id, _, _, scope) in LAYOUT_TABLE {
        let Some(ctrl) = (unsafe { get_ctrl(hwnd, id) }) else {
            continue;
        };
        let cmd = if control_visible(id, scope, active_page, rem_mode) {
            SW_SHOW
        } else {
            SW_HIDE
        };
        unsafe {
            let _ = ShowWindow(ctrl, cmd);
        }
    }
    unsafe {
        let _ = InvalidateRect(Some(hwnd), None, false);
        if let Some(pane) = with_active(|s| s.scroll_pane)
            && !pane.is_invalid()
        {
            let _ = InvalidateRect(Some(pane), None, false);
        }
    }
}

/// 在 `WM_DPICHANGED` 时按新 DPI 与当前提醒模式重排全部子控件并切换字体，保留所有已输入内容与选项。
pub(in crate::settings_dialog) unsafe fn apply_layout(
    hwnd: HWND,
    dpi: i32,
    fonts: FontHandles,
    rem_mode: usize,
) {
    with_active(|s| {
        s.scroll = crate::ui::scroll_pane::ScrollState::default();
        s.pane_cache = None;
    });
    for &(id, base_r, slot, scope) in LAYOUT_TABLE {
        let r = if id == ID_REM_AT {
            rem_at_frame(rem_mode).edit_inner()
        } else {
            base_r
        };
        let Some(ctrl) = (unsafe { get_ctrl(hwnd, id) }) else {
            continue;
        };
        let (tx, ty) = match scope {
            PageScope::Common => (r.x, r.y),
            PageScope::Page(_) => (r.x - SIDEBAR_W, r.y - HEADER_H),
        };
        unsafe {
            match slot {
                Body => set_child_font(ctrl, fonts.body),
                Combo => dropdown::update_style(ctrl, fonts.body, dpi),
                Semibold => set_child_font(ctrl, fonts.semibold),
                Section => set_child_font(ctrl, fonts.section),
                Caption => set_child_font(ctrl, fonts.caption),
                Segmented => segmented::update_style(ctrl, (fonts.body, fonts.semibold), dpi),
                Slider => slider::update_style(ctrl, fonts.body, dpi),
            }
            move_child(ctrl, dpi, tx, ty, r.w, r.h);
        }
    }
    unsafe { sync_host_layout(hwnd) };
}

#[cfg(test)]
use super::{BoxRect, PAGE_FOCUS_REM, br};
#[cfg(test)]
mod tests;
