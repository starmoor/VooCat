//! 设置面板子控件 `WM_DPICHANGED` 重排表与 5 分页显隐切换。

use windows::Win32::Graphics::Gdi::InvalidateRect;
use windows::Win32::UI::WindowsAndMessaging::{SW_HIDE, SW_SHOW, SetWindowTextW, ShowWindow};
use windows::core::PCWSTR;

use crate::{
    to_wide,
    ui::{move_child, segmented, set_child_font},
};

use super::super::sidebar::PAGE_TITLES;
use super::super::*;
use super::{
    BoxRect, FontHandles, PAGE_ADVANCED, PAGE_APPEARANCE, PAGE_AUDIO, PAGE_COMPANION,
    PAGE_LLM_MODS, R_AMBIENT_VOL, R_BASE_URL, R_CAT_NAME, R_DATA_DIR, R_INST_LIST, R_KEY,
    R_MOD_LIST, R_MODEL, R_MODEL_PICK, R_POMO_BREAK, R_POMO_FOCUS, R_REM_AT, R_REM_DAYS, R_REM_DEL,
    R_REM_EVERY, R_REM_HINT, R_REM_LIST, R_REM_PRUNE, R_REM_TEXT, R_REM_TOGGLE, R_REM_WINDOW,
    R_VOLUME, R_WEATHER_CITY, br, rem_at_frame,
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
    common(ID_PAGE_TITLE, br(156, 14, 320, 24), Section),
    common(ID_CANCEL, br(544, 600, 82, 28), Body),
    common(ID_SAVE, br(638, 600, 82, 28), Semibold),
    // Page 0: 陪伴与行为
    item(PAGE_COMPANION, ID_LBL_WANDER, br(172, 56, 120, 18), Body),
    item(PAGE_COMPANION, ID_WANDER, br(500, 52, 204, 26), Segmented),
    item(PAGE_COMPANION, ID_DND, br(172, 90, 532, 26), Body),
    item(PAGE_COMPANION, ID_AUTOSTART, br(172, 128, 532, 26), Body),
    item(
        PAGE_COMPANION,
        ID_LBL_POMO_FOCUS,
        br(172, 170, 88, 18),
        Body,
    ),
    item(PAGE_COMPANION, ID_POMO_HINT, br(264, 171, 96, 16), Caption),
    item(
        PAGE_COMPANION,
        ID_POMO_FOCUS,
        R_POMO_FOCUS.edit_inner(),
        Body,
    ),
    item(
        PAGE_COMPANION,
        ID_UNIT_POMO_FOCUS,
        br(532, 170, 28, 18),
        Body,
    ),
    item(
        PAGE_COMPANION,
        ID_LBL_POMO_BREAK,
        br(572, 170, 32, 18),
        Body,
    ),
    item(
        PAGE_COMPANION,
        ID_POMO_BREAK,
        R_POMO_BREAK.edit_inner(),
        Body,
    ),
    item(
        PAGE_COMPANION,
        ID_UNIT_POMO_BREAK,
        br(660, 170, 28, 18),
        Body,
    ),
    item(PAGE_COMPANION, ID_SEC_REM, br(172, 222, 88, 18), Section),
    item(PAGE_COMPANION, ID_REM_PRUNE, R_REM_PRUNE, Body),
    item(PAGE_COMPANION, ID_REM_LIST, R_REM_LIST.list_inner(), Body),
    item(PAGE_COMPANION, ID_REM_TOGGLE, R_REM_TOGGLE, Body),
    item(PAGE_COMPANION, ID_REM_DEL, R_REM_DEL, Body),
    item(
        PAGE_COMPANION,
        ID_REM_MODE,
        br(172, 316, 216, 26),
        Segmented,
    ),
    item(PAGE_COMPANION, ID_REM_HINT, R_REM_HINT, Caption),
    item(PAGE_COMPANION, ID_REM_TEXT, R_REM_TEXT.edit_inner(), Body),
    item(PAGE_COMPANION, ID_UNIT_EVERY, br(394, 356, 16, 18), Body),
    item(PAGE_COMPANION, ID_REM_EVERY, R_REM_EVERY.edit_inner(), Body),
    item(PAGE_COMPANION, ID_UNIT_MIN, br(464, 356, 16, 18), Body),
    item(
        PAGE_COMPANION,
        ID_REM_WINDOW,
        R_REM_WINDOW.edit_inner(),
        Body,
    ),
    item(PAGE_COMPANION, ID_REM_AT, R_REM_AT.edit_inner(), Body),
    item(PAGE_COMPANION, ID_REM_DAYS, R_REM_DAYS.edit_inner(), Body),
    item(PAGE_COMPANION, ID_REM_ADD, br(608, 352, 96, 26), Body),
    item(PAGE_COMPANION, ID_SEC_INST, br(172, 418, 88, 18), Section),
    item(PAGE_COMPANION, ID_INST_NEW, br(608, 414, 96, 26), Body),
    item(PAGE_COMPANION, ID_INST_LIST, R_INST_LIST.list_inner(), Body),
    item(PAGE_COMPANION, ID_INST_STOP, br(608, 446, 96, 26), Body),
    item(PAGE_COMPANION, ID_INST_DEL, br(608, 478, 96, 26), Body),
    item(PAGE_COMPANION, ID_LBL_CAT_NAME, br(172, 520, 44, 18), Body),
    item(PAGE_COMPANION, ID_CAT_NAME, R_CAT_NAME.edit_inner(), Body),
    item(PAGE_COMPANION, ID_INST_RENAME, br(608, 516, 96, 26), Body),
    // Page 1: 外观与天气
    item(
        PAGE_APPEARANCE,
        ID_LBL_BUBBLE_SKIN,
        br(172, 58, 120, 18),
        Body,
    ),
    item(PAGE_APPEARANCE, ID_BUBBLE_SKIN, br(534, 53, 170, 26), Combo),
    item(
        PAGE_APPEARANCE,
        ID_MOONLIGHT_TINT,
        br(172, 94, 532, 26),
        Body,
    ),
    item(
        PAGE_APPEARANCE,
        ID_LBL_ACCESSORY,
        br(172, 140, 120, 18),
        Body,
    ),
    item(PAGE_APPEARANCE, ID_ACCESSORY, br(534, 135, 170, 26), Combo),
    item(
        PAGE_APPEARANCE,
        ID_LBL_SHADOW_STYLE,
        br(172, 181, 120, 18),
        Body,
    ),
    item(
        PAGE_APPEARANCE,
        ID_SHADOW_STYLE,
        br(514, 176, 190, 26),
        Segmented,
    ),
    item(
        PAGE_APPEARANCE,
        ID_LBL_WEATHER_MODE,
        br(172, 238, 120, 18),
        Body,
    ),
    item(
        PAGE_APPEARANCE,
        ID_WEATHER_MODE,
        br(488, 234, 216, 26),
        Segmented,
    ),
    item(
        PAGE_APPEARANCE,
        ID_LBL_WEATHER_MANUAL,
        br(172, 280, 120, 18),
        Body,
    ),
    item(
        PAGE_APPEARANCE,
        ID_WEATHER_MANUAL,
        br(534, 275, 170, 26),
        Combo,
    ),
    item(
        PAGE_APPEARANCE,
        ID_LBL_WEATHER_CITY,
        br(172, 322, 120, 18),
        Body,
    ),
    item(
        PAGE_APPEARANCE,
        ID_WEATHER_CITY,
        R_WEATHER_CITY.edit_inner(),
        Body,
    ),
    // Page 2: 声音与白噪音
    item(PAGE_AUDIO, ID_LBL_VOLUME, br(172, 58, 160, 18), Body),
    item(PAGE_AUDIO, ID_VOLUME, R_VOLUME.edit_inner(), Body),
    item(PAGE_AUDIO, ID_MUTED, br(172, 96, 532, 26), Body),
    item(
        PAGE_AUDIO,
        ID_LBL_AMBIENT_SOUND,
        br(172, 158, 120, 18),
        Body,
    ),
    item(PAGE_AUDIO, ID_AMBIENT_SOUND, br(534, 153, 170, 26), Combo),
    item(PAGE_AUDIO, ID_LBL_AMBIENT_VOL, br(172, 200, 160, 18), Body),
    item(PAGE_AUDIO, ID_AMBIENT_VOL, R_AMBIENT_VOL.edit_inner(), Body),
    item(
        PAGE_AUDIO,
        ID_AMBIENT_FOLLOW_POMO,
        br(172, 238, 532, 26),
        Body,
    ),
    // Page 3: 对话与 Mod
    item(PAGE_LLM_MODS, ID_LLM_ENABLED, br(172, 52, 532, 26), Body),
    item(PAGE_LLM_MODS, ID_LBL_PROVIDER, br(172, 94, 80, 18), Body),
    item(
        PAGE_LLM_MODS,
        ID_LLM_PROVIDER,
        br(464, 90, 240, 26),
        Segmented,
    ),
    item(PAGE_LLM_MODS, ID_LBL_MODEL, br(172, 132, 68, 18), Body),
    item(PAGE_LLM_MODS, ID_LLM_MODEL, R_MODEL.edit_inner(), Body),
    item(PAGE_LLM_MODS, ID_LLM_MODEL_PICK, R_MODEL_PICK, Body),
    item(
        PAGE_LLM_MODS,
        ID_LLM_MODEL_FETCH,
        br(642, 128, 62, 26),
        Body,
    ),
    item(
        PAGE_LLM_MODS,
        ID_LLM_MODEL_HINT,
        br(252, 155, 452, 15),
        Caption,
    ),
    item(PAGE_LLM_MODS, ID_LBL_BASE_URL, br(172, 182, 68, 18), Body),
    item(
        PAGE_LLM_MODS,
        ID_LLM_BASE_URL,
        R_BASE_URL.edit_inner(),
        Body,
    ),
    item(PAGE_LLM_MODS, ID_LBL_KEY, br(172, 220, 68, 18), Body),
    item(PAGE_LLM_MODS, ID_LLM_KEY, R_KEY.edit_inner(), Body),
    item(PAGE_LLM_MODS, ID_SEC_MODS, br(172, 274, 88, 18), Section),
    item(PAGE_LLM_MODS, ID_MOD_TOGGLE, br(376, 270, 72, 26), Body),
    item(PAGE_LLM_MODS, ID_MOD_RELOAD, br(454, 270, 66, 26), Body),
    item(PAGE_LLM_MODS, ID_MOD_IMPORT, br(526, 270, 96, 26), Body),
    item(PAGE_LLM_MODS, ID_MOD_UNINSTALL, br(628, 270, 76, 26), Body),
    item(PAGE_LLM_MODS, ID_MOD_LIST, R_MOD_LIST.list_inner(), Body),
    item(PAGE_LLM_MODS, ID_MOD_HINT, br(172, 400, 532, 28), Caption),
    item(PAGE_LLM_MODS, ID_SEC_TOKEN, br(172, 458, 88, 18), Section),
    item(PAGE_LLM_MODS, ID_TOKEN_NOTE, br(264, 459, 200, 16), Caption),
    item(PAGE_LLM_MODS, ID_TOKEN_REFRESH, br(640, 454, 64, 26), Body),
    item(PAGE_LLM_MODS, ID_TOKEN_TEXT, br(172, 486, 532, 80), Caption),
    // Page 4: 高级与数据
    item(PAGE_ADVANCED, ID_LBL_DATA_DIR, br(172, 60, 68, 18), Body),
    item(PAGE_ADVANCED, ID_DATA_DIR, R_DATA_DIR.edit_inner(), Body),
    item(PAGE_ADVANCED, ID_DATA_DIR_OPEN, br(564, 56, 66, 26), Body),
    item(PAGE_ADVANCED, ID_DATA_DIR_CHANGE, br(636, 56, 68, 26), Body),
    item(
        PAGE_ADVANCED,
        ID_DATA_DIR_HINT,
        br(172, 92, 532, 36),
        Caption,
    ),
    item(
        PAGE_ADVANCED,
        ID_SHOW_DEBUG_MENU,
        br(172, 168, 532, 26),
        Body,
    ),
];

fn control_visible(id: i32, scope: PageScope, active_page: usize, rem_mode: usize) -> bool {
    match scope {
        PageScope::Common => true,
        PageScope::Page(p) if p != active_page => false,
        PageScope::Page(_) => match id {
            ID_UNIT_EVERY | ID_UNIT_MIN | ID_REM_EVERY | ID_REM_WINDOW => rem_mode == 0,
            ID_REM_AT => rem_mode != 0,
            ID_REM_DAYS => rem_mode == 1,
            _ => true,
        },
    }
}

/// 切换左侧导航分页时同步显隐全部子控件并更新顶部大标题，保留各页所有输入内容。
pub(in crate::settings_dialog) unsafe fn sync_page_visibility(
    hwnd: HWND,
    active_page: usize,
    rem_mode: usize,
) {
    let title = PAGE_TITLES
        .get(active_page)
        .copied()
        .unwrap_or(PAGE_TITLES[0]);
    if let Ok(title_ctrl) = unsafe { GetDlgItem(Some(hwnd), ID_PAGE_TITLE) } {
        let wide = to_wide(title);
        unsafe {
            let _ = SetWindowTextW(title_ctrl, PCWSTR(wide.as_ptr()));
            let _ = InvalidateRect(Some(title_ctrl), None, true);
        }
    }
    for &(id, _, _, scope) in LAYOUT_TABLE {
        let Ok(ctrl) = (unsafe { GetDlgItem(Some(hwnd), id) }) else {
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
    }
}

/// 在 `WM_DPICHANGED` 时按新 DPI 与当前提醒模式重排全部子控件并切换字体，保留所有已输入内容与选项。
pub(in crate::settings_dialog) unsafe fn apply_layout(
    hwnd: HWND,
    dpi: i32,
    fonts: FontHandles,
    rem_mode: usize,
) {
    for &(id, base_r, slot, _) in LAYOUT_TABLE {
        let r = if id == ID_REM_AT {
            rem_at_frame(rem_mode).edit_inner()
        } else {
            base_r
        };
        let Ok(ctrl) = (unsafe { GetDlgItem(Some(hwnd), id) }) else {
            continue;
        };
        let move_h = if matches!(slot, Combo) { 180 } else { r.h };
        unsafe {
            match slot {
                Body | Combo => set_child_font(ctrl, fonts.body),
                Semibold => set_child_font(ctrl, fonts.semibold),
                Section => set_child_font(ctrl, fonts.section),
                Caption => set_child_font(ctrl, fonts.caption),
                Segmented => segmented::update_style(ctrl, (fonts.body, fonts.semibold), dpi),
            }
            move_child(ctrl, dpi, r.x, r.y, r.w, move_h);
        }
    }
}

#[cfg(test)]
mod tests;
