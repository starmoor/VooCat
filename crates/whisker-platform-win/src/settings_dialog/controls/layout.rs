//! 设置面板子控件 `WM_DPICHANGED`/`WM_SIZE` 重排表、滚动视口同步与 7 分页显隐切换。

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
        segmented, set_child_font,
    },
};

use super::super::sidebar::{PAGE_TITLES, SIDEBAR_W};
use super::super::*;
use super::{
    BoxRect, FOOTER_H, FontHandles, HEADER_H, PAGE_ADVANCED, PAGE_APPEARANCE, PAGE_AUDIO,
    PAGE_COMPANION, PAGE_FOCUS_REM, PAGE_LLM_MODS, PAGE_UPDATE, R_AMBIENT_VOL, R_BASE_URL,
    R_BEDTIME, R_CAT_NAME, R_DATA_DIR, R_INST_LIST, R_KEY, R_MOD_LIST, R_MODEL, R_MODEL_PICK,
    R_POMO_BREAK, R_POMO_FOCUS, R_REM_AT, R_REM_EVERY, R_REM_HINT, R_REM_PRUNE, R_REM_TEXT,
    R_REM_WINDOW, R_UPDATE_NOTES, R_UPDATE_URL, R_VOLUME, R_WEATHER_CITY, br, page_content_height,
    rem_at_frame,
};

#[derive(Clone, Copy)]
enum FontSlot {
    Body,
    Semibold,
    Section,
    Caption,
    Segmented,
    Combo,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PageScope {
    Page(usize),
    Common,
}

type LayoutRow = (i32, BoxRect, FontSlot, PageScope);

const fn common(id: i32, r: BoxRect, slot: FontSlot) -> LayoutRow {
    (id, r, slot, PageScope::Common)
}

const fn item(page: usize, id: i32, r: BoxRect, slot: FontSlot) -> LayoutRow {
    (id, r, slot, PageScope::Page(page))
}

use FontSlot::{Body, Caption, Combo, Section, Segmented, Semibold};

const LAYOUT_TABLE: &[LayoutRow] = &[
    // 顶部当前分类大标题与固定底栏按钮（全分页常驻）
    common(ID_PAGE_TITLE, br(196, 14, 320, 24), Section),
    common(ID_CANCEL, br(584, 600, 82, 28), Body),
    common(ID_SAVE, br(678, 600, 82, 28), Semibold),
    // Page 0: 陪伴与行为
    item(PAGE_COMPANION, ID_LBL_WANDER, br(212, 56, 120, 18), Body),
    item(PAGE_COMPANION, ID_WANDER, br(540, 52, 204, 26), Segmented),
    item(PAGE_COMPANION, ID_DND, br(212, 90, 532, 26), Body),
    item(PAGE_COMPANION, ID_AUTOSTART, br(212, 128, 532, 26), Body),
    item(PAGE_COMPANION, ID_SEC_INST, br(212, 198, 88, 18), Section),
    item(PAGE_COMPANION, ID_INST_NEW, br(648, 194, 96, 26), Body),
    item(PAGE_COMPANION, ID_INST_LIST, R_INST_LIST.list_inner(), Body),
    item(PAGE_COMPANION, ID_INST_STOP, br(648, 226, 96, 26), Body),
    item(PAGE_COMPANION, ID_INST_DEL, br(648, 258, 96, 26), Body),
    item(PAGE_COMPANION, ID_LBL_CAT_NAME, br(212, 300, 44, 18), Body),
    item(PAGE_COMPANION, ID_CAT_NAME, R_CAT_NAME.edit_inner(), Body),
    item(PAGE_COMPANION, ID_INST_RENAME, br(648, 296, 96, 26), Body),
    // Page 1: 外观与天气（卡片1 明暗/主题/气泡/画质 / 卡片2 配饰混搭 / 卡片3 微天气）
    item(
        PAGE_APPEARANCE,
        ID_LBL_UI_COLOR_MODE,
        br(212, 58, 100, 18),
        Body,
    ),
    item(
        PAGE_APPEARANCE,
        ID_UI_COLOR_MODE,
        br(504, 53, 240, 26),
        Segmented,
    ),
    item(
        PAGE_APPEARANCE,
        ID_LBL_UI_THEME,
        br(212, 100, 100, 18),
        Body,
    ),
    item(
        PAGE_APPEARANCE,
        ID_UI_THEME,
        br(474, 95, 270, 26),
        Segmented,
    ),
    item(
        PAGE_APPEARANCE,
        ID_LBL_BUBBLE_SKIN,
        br(212, 142, 120, 18),
        Body,
    ),
    item(
        PAGE_APPEARANCE,
        ID_BUBBLE_SKIN,
        br(574, 137, 170, 26),
        Combo,
    ),
    item(
        PAGE_APPEARANCE,
        ID_MOONLIGHT_TINT,
        br(212, 178, 532, 26),
        Body,
    ),
    item(
        PAGE_APPEARANCE,
        ID_LBL_SHADOW_STYLE,
        br(212, 224, 120, 18),
        Body,
    ),
    item(
        PAGE_APPEARANCE,
        ID_SHADOW_STYLE,
        br(554, 219, 190, 26),
        Segmented,
    ),
    item(
        PAGE_APPEARANCE,
        ID_LBL_ACCESSORY,
        br(212, 277, 120, 18),
        Body,
    ),
    item(
        PAGE_APPEARANCE,
        ID_ACCESSORY,
        br(504, 273, 240, 26),
        Segmented,
    ),
    item(
        PAGE_APPEARANCE,
        ID_ACC_STRAW_HAT,
        br(212, 312, 532, 26),
        Body,
    ),
    item(
        PAGE_APPEARANCE,
        ID_ACC_STAR_CLIP,
        br(212, 350, 532, 26),
        Body,
    ),
    item(PAGE_APPEARANCE, ID_ACC_GLASSES, br(212, 389, 532, 26), Body),
    item(
        PAGE_APPEARANCE,
        ID_LBL_WEATHER_MODE,
        br(212, 446, 120, 18),
        Body,
    ),
    item(
        PAGE_APPEARANCE,
        ID_WEATHER_MODE,
        br(528, 442, 216, 26),
        Segmented,
    ),
    item(
        PAGE_APPEARANCE,
        ID_LBL_WEATHER_MANUAL,
        br(212, 488, 120, 18),
        Body,
    ),
    item(
        PAGE_APPEARANCE,
        ID_WEATHER_MANUAL,
        br(574, 483, 170, 26),
        Combo,
    ),
    item(
        PAGE_APPEARANCE,
        ID_LBL_WEATHER_CITY,
        br(212, 530, 120, 18),
        Body,
    ),
    item(
        PAGE_APPEARANCE,
        ID_WEATHER_CITY,
        R_WEATHER_CITY.edit_inner(),
        Body,
    ),
    // Page 2: 声音与白噪音
    item(PAGE_AUDIO, ID_LBL_VOLUME, br(212, 58, 160, 18), Body),
    item(PAGE_AUDIO, ID_VOLUME, R_VOLUME.edit_inner(), Body),
    item(PAGE_AUDIO, ID_MUTED, br(212, 96, 532, 26), Body),
    item(
        PAGE_AUDIO,
        ID_LBL_AMBIENT_SOUND,
        br(212, 158, 120, 18),
        Body,
    ),
    item(PAGE_AUDIO, ID_AMBIENT_SOUND, br(574, 153, 170, 26), Combo),
    item(PAGE_AUDIO, ID_LBL_AMBIENT_VOL, br(212, 200, 160, 18), Body),
    item(PAGE_AUDIO, ID_AMBIENT_VOL, R_AMBIENT_VOL.edit_inner(), Body),
    item(
        PAGE_AUDIO,
        ID_AMBIENT_FOLLOW_POMO,
        br(212, 238, 532, 26),
        Body,
    ),
    // Page 3: 对话与 Mod
    item(PAGE_LLM_MODS, ID_LLM_ENABLED, br(212, 52, 532, 26), Body),
    item(PAGE_LLM_MODS, ID_LBL_PROVIDER, br(212, 94, 80, 18), Body),
    item(
        PAGE_LLM_MODS,
        ID_LLM_PROVIDER,
        br(504, 90, 240, 26),
        Segmented,
    ),
    item(PAGE_LLM_MODS, ID_LBL_MODEL, br(212, 132, 68, 18), Body),
    item(PAGE_LLM_MODS, ID_LLM_MODEL, R_MODEL.edit_inner(), Body),
    item(PAGE_LLM_MODS, ID_LLM_MODEL_PICK, R_MODEL_PICK, Body),
    item(
        PAGE_LLM_MODS,
        ID_LLM_MODEL_FETCH,
        br(682, 128, 62, 26),
        Body,
    ),
    item(
        PAGE_LLM_MODS,
        ID_LLM_MODEL_HINT,
        br(292, 155, 452, 15),
        Caption,
    ),
    item(PAGE_LLM_MODS, ID_LBL_BASE_URL, br(212, 182, 68, 18), Body),
    item(
        PAGE_LLM_MODS,
        ID_LLM_BASE_URL,
        R_BASE_URL.edit_inner(),
        Body,
    ),
    item(PAGE_LLM_MODS, ID_LBL_KEY, br(212, 220, 68, 18), Body),
    item(PAGE_LLM_MODS, ID_LLM_KEY, R_KEY.edit_inner(), Body),
    item(PAGE_LLM_MODS, ID_SEC_MODS, br(212, 274, 88, 18), Section),
    item(PAGE_LLM_MODS, ID_MOD_TOGGLE, br(416, 270, 72, 26), Body),
    item(PAGE_LLM_MODS, ID_MOD_RELOAD, br(494, 270, 66, 26), Body),
    item(PAGE_LLM_MODS, ID_MOD_IMPORT, br(566, 270, 96, 26), Body),
    item(PAGE_LLM_MODS, ID_MOD_UNINSTALL, br(668, 270, 76, 26), Body),
    item(PAGE_LLM_MODS, ID_MOD_LIST, R_MOD_LIST.list_inner(), Body),
    item(PAGE_LLM_MODS, ID_MOD_HINT, br(212, 400, 532, 28), Caption),
    item(PAGE_LLM_MODS, ID_SEC_TOKEN, br(212, 458, 88, 18), Section),
    item(PAGE_LLM_MODS, ID_TOKEN_NOTE, br(304, 459, 200, 16), Caption),
    item(PAGE_LLM_MODS, ID_TOKEN_REFRESH, br(680, 454, 64, 26), Body),
    item(PAGE_LLM_MODS, ID_TOKEN_TEXT, br(212, 486, 532, 80), Caption),
    // Page 4: 高级与数据
    item(PAGE_ADVANCED, ID_LBL_DATA_DIR, br(212, 60, 68, 18), Body),
    item(PAGE_ADVANCED, ID_DATA_DIR, R_DATA_DIR.edit_inner(), Body),
    item(PAGE_ADVANCED, ID_DATA_DIR_OPEN, br(604, 56, 66, 26), Body),
    item(PAGE_ADVANCED, ID_DATA_DIR_CHANGE, br(676, 56, 68, 26), Body),
    item(
        PAGE_ADVANCED,
        ID_DATA_DIR_HINT,
        br(212, 92, 532, 36),
        Caption,
    ),
    item(
        PAGE_ADVANCED,
        ID_SHOW_DEBUG_MENU,
        br(212, 168, 532, 26),
        Body,
    ),
    item(PAGE_ADVANCED, ID_SEC_FONT, br(212, 228, 220, 18), Section),
    item(PAGE_ADVANCED, ID_UI_FONT_COPY, br(568, 224, 84, 26), Body),
    item(PAGE_ADVANCED, ID_UI_FONT_RESET, br(660, 224, 84, 26), Body),
    item(PAGE_ADVANCED, ID_LBL_UI_FONT, br(212, 268, 72, 18), Body),
    item(PAGE_ADVANCED, ID_UI_FONT, br(394, 264, 350, 26), Combo),
    item(
        PAGE_ADVANCED,
        ID_LBL_UI_FONT_SIZE,
        br(212, 308, 68, 18),
        Body,
    ),
    item(PAGE_ADVANCED, ID_UI_FONT_SIZE, br(290, 304, 170, 26), Combo),
    item(
        PAGE_ADVANCED,
        ID_LBL_UI_FONT_WEIGHT,
        br(488, 308, 68, 18),
        Body,
    ),
    item(
        PAGE_ADVANCED,
        ID_UI_FONT_WEIGHT,
        br(574, 304, 170, 26),
        Combo,
    ),
    item(
        PAGE_ADVANCED,
        ID_UI_FONT_PREVIEW_MAIN,
        br(212, 346, 532, 22),
        Body,
    ),
    item(
        PAGE_ADVANCED,
        ID_UI_FONT_PREVIEW_SUB,
        br(212, 372, 532, 38),
        Caption,
    ),
    item(
        PAGE_ADVANCED,
        ID_SEC_MENU_TUNE,
        br(212, 444, 240, 18),
        Section,
    ),
    item(
        PAGE_ADVANCED,
        ID_LBL_MENU_FONT_SIZE,
        br(212, 482, 68, 18),
        Body,
    ),
    item(
        PAGE_ADVANCED,
        ID_MENU_FONT_SIZE,
        br(290, 478, 170, 26),
        Combo,
    ),
    item(
        PAGE_ADVANCED,
        ID_LBL_MENU_ITEM_RATIO,
        br(488, 482, 68, 18),
        Body,
    ),
    item(
        PAGE_ADVANCED,
        ID_MENU_ITEM_RATIO,
        br(574, 478, 170, 26),
        Combo,
    ),
    item(
        PAGE_ADVANCED,
        ID_LBL_MENU_TEXT_OFFSET,
        br(212, 524, 68, 18),
        Body,
    ),
    item(
        PAGE_ADVANCED,
        ID_MENU_TEXT_OFFSET,
        br(290, 520, 170, 26),
        Combo,
    ),
    item(
        PAGE_ADVANCED,
        ID_LBL_MENU_EMBOLDEN,
        br(488, 524, 68, 18),
        Body,
    ),
    item(
        PAGE_ADVANCED,
        ID_MENU_EMBOLDEN,
        br(574, 520, 170, 26),
        Combo,
    ),
    // Page 5: 专注与提醒（番茄钟预设胶囊 + 晚安时间 + 自绘提醒卡片 + 星期多选胶囊）
    item(
        PAGE_FOCUS_REM,
        ID_SEC_FOCUS_POMO,
        br(212, 54, 200, 18),
        Section,
    ),
    item(
        PAGE_FOCUS_REM,
        ID_LBL_POMO_FOCUS,
        br(212, 118, 88, 18),
        Body,
    ),
    item(PAGE_FOCUS_REM, ID_POMO_HINT, br(304, 119, 96, 16), Caption),
    item(
        PAGE_FOCUS_REM,
        ID_POMO_FOCUS,
        R_POMO_FOCUS.edit_inner(),
        Body,
    ),
    item(
        PAGE_FOCUS_REM,
        ID_UNIT_POMO_FOCUS,
        br(572, 118, 28, 18),
        Body,
    ),
    item(
        PAGE_FOCUS_REM,
        ID_LBL_POMO_BREAK,
        br(612, 118, 32, 18),
        Body,
    ),
    item(
        PAGE_FOCUS_REM,
        ID_POMO_BREAK,
        R_POMO_BREAK.edit_inner(),
        Body,
    ),
    item(
        PAGE_FOCUS_REM,
        ID_UNIT_POMO_BREAK,
        br(700, 118, 28, 18),
        Body,
    ),
    item(PAGE_FOCUS_REM, ID_LBL_BEDTIME, br(212, 156, 88, 18), Body),
    item(
        PAGE_FOCUS_REM,
        ID_BEDTIME_HINT,
        br(304, 157, 320, 16),
        Caption,
    ),
    item(PAGE_FOCUS_REM, ID_BEDTIME, R_BEDTIME.edit_inner(), Body),
    item(PAGE_FOCUS_REM, ID_SEC_REM, br(212, 222, 88, 18), Section),
    item(PAGE_FOCUS_REM, ID_REM_PRUNE, R_REM_PRUNE, Body),
    item(
        PAGE_FOCUS_REM,
        ID_REM_MODE,
        br(212, 428, 216, 26),
        Segmented,
    ),
    item(PAGE_FOCUS_REM, ID_REM_HINT, R_REM_HINT, Caption),
    item(PAGE_FOCUS_REM, ID_REM_TEXT, R_REM_TEXT.edit_inner(), Body),
    item(PAGE_FOCUS_REM, ID_REM_ADD, br(648, 464, 96, 26), Body),
    item(PAGE_FOCUS_REM, ID_UNIT_EVERY, br(212, 508, 16, 18), Body),
    item(PAGE_FOCUS_REM, ID_REM_EVERY, R_REM_EVERY.edit_inner(), Body),
    item(PAGE_FOCUS_REM, ID_UNIT_MIN, br(292, 508, 16, 18), Body),
    item(
        PAGE_FOCUS_REM,
        ID_REM_WINDOW,
        R_REM_WINDOW.edit_inner(),
        Body,
    ),
    item(PAGE_FOCUS_REM, ID_REM_AT, R_REM_AT.edit_inner(), Body),
    // Page 6: 软件更新
    item(PAGE_UPDATE, ID_SEC_UPDATE, br(212, 60, 260, 20), Section),
    item(PAGE_UPDATE, ID_UPDATE_CHECK, br(540, 56, 94, 26), Body),
    item(
        PAGE_UPDATE,
        ID_UPDATE_INSTALL,
        br(642, 56, 102, 26),
        Semibold,
    ),
    item(
        PAGE_UPDATE,
        ID_UPDATE_AUTO_CHECK,
        br(212, 100, 532, 26),
        Body,
    ),
    item(PAGE_UPDATE, ID_LBL_UPDATE_URL, br(212, 148, 68, 18), Body),
    item(PAGE_UPDATE, ID_UPDATE_URL, R_UPDATE_URL.edit_inner(), Body),
    item(
        PAGE_UPDATE,
        ID_UPDATE_URL_HINT,
        br(212, 180, 532, 30),
        Caption,
    ),
    item(
        PAGE_UPDATE,
        ID_SEC_UPDATE_NOTES,
        br(212, 244, 240, 18),
        Section,
    ),
    item(
        PAGE_UPDATE,
        ID_UPDATE_OPEN_PAGE,
        br(642, 240, 102, 26),
        Body,
    ),
    item(PAGE_UPDATE, ID_UPDATE_STATUS, br(212, 286, 532, 20), Body),
    item(
        PAGE_UPDATE,
        ID_UPDATE_NOTES,
        R_UPDATE_NOTES.edit_inner(),
        Caption,
    ),
];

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
            }
            move_child(ctrl, dpi, tx, ty, r.w, r.h);
        }
    }
    unsafe { sync_host_layout(hwnd) };
}

#[cfg(test)]
mod tests;
