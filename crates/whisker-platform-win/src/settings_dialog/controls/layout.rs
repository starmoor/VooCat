//! 设置面板子控件 `WM_DPICHANGED` 重排表与 6 分页显隐切换。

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
    PAGE_LLM_MODS, PAGE_REMINDERS, R_AMBIENT_VOL, R_BASE_URL, R_CAT_NAME, R_DATA_DIR, R_INST_LIST,
    R_KEY, R_MOD_LIST, R_MODEL, R_MODEL_PICK, R_POMO_BREAK, R_POMO_FOCUS, R_REM_AT, R_REM_DAYS,
    R_REM_DEL, R_REM_EVERY, R_REM_HINT, R_REM_LIST, R_REM_PRUNE, R_REM_TEXT, R_REM_TOGGLE,
    R_REM_WINDOW, R_VOLUME, R_WEATHER_CITY, br, rem_at_frame,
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
    item(
        PAGE_COMPANION,
        ID_LBL_POMO_FOCUS,
        br(212, 170, 88, 18),
        Body,
    ),
    item(PAGE_COMPANION, ID_POMO_HINT, br(304, 171, 96, 16), Caption),
    item(
        PAGE_COMPANION,
        ID_POMO_FOCUS,
        R_POMO_FOCUS.edit_inner(),
        Body,
    ),
    item(
        PAGE_COMPANION,
        ID_UNIT_POMO_FOCUS,
        br(572, 170, 28, 18),
        Body,
    ),
    item(
        PAGE_COMPANION,
        ID_LBL_POMO_BREAK,
        br(612, 170, 32, 18),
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
        br(700, 170, 28, 18),
        Body,
    ),
    item(PAGE_COMPANION, ID_SEC_INST, br(212, 226, 88, 18), Section),
    item(PAGE_COMPANION, ID_INST_NEW, br(648, 222, 96, 26), Body),
    item(PAGE_COMPANION, ID_INST_LIST, R_INST_LIST.list_inner(), Body),
    item(PAGE_COMPANION, ID_INST_STOP, br(648, 254, 96, 26), Body),
    item(PAGE_COMPANION, ID_INST_DEL, br(648, 286, 96, 26), Body),
    item(PAGE_COMPANION, ID_LBL_CAT_NAME, br(212, 328, 44, 18), Body),
    item(PAGE_COMPANION, ID_CAT_NAME, R_CAT_NAME.edit_inner(), Body),
    item(PAGE_COMPANION, ID_INST_RENAME, br(648, 324, 96, 26), Body),
    // Page 1: 定时提醒（日程软件式独立双卡布局）
    item(PAGE_REMINDERS, ID_SEC_REM_NEW, br(212, 56, 88, 18), Section),
    item(PAGE_REMINDERS, ID_REM_HINT, R_REM_HINT, Caption),
    item(PAGE_REMINDERS, ID_LBL_REM_TEXT, br(212, 94, 68, 18), Body),
    item(PAGE_REMINDERS, ID_REM_TEXT, R_REM_TEXT.edit_inner(), Body),
    item(PAGE_REMINDERS, ID_LBL_REM_MODE, br(212, 132, 68, 18), Body),
    item(
        PAGE_REMINDERS,
        ID_REM_MODE,
        br(288, 128, 252, 26),
        Segmented,
    ),
    item(PAGE_REMINDERS, ID_REM_ADD, br(636, 128, 108, 26), Semibold),
    item(PAGE_REMINDERS, ID_UNIT_EVERY, br(212, 176, 68, 18), Body),
    item(PAGE_REMINDERS, ID_REM_EVERY, R_REM_EVERY.edit_inner(), Body),
    item(PAGE_REMINDERS, ID_UNIT_MIN, br(358, 176, 36, 18), Body),
    item(PAGE_REMINDERS, ID_LBL_REM_AT, br(212, 176, 68, 18), Body),
    item(PAGE_REMINDERS, ID_REM_AT, R_REM_AT.edit_inner(), Body),
    item(PAGE_REMINDERS, ID_REM_P1, br(412, 172, 76, 26), Body),
    item(PAGE_REMINDERS, ID_REM_P2, br(496, 172, 76, 26), Body),
    item(PAGE_REMINDERS, ID_REM_P3, br(580, 172, 76, 26), Body),
    item(PAGE_REMINDERS, ID_REM_P4, br(664, 172, 80, 26), Body),
    item(PAGE_REMINDERS, ID_LBL_REM_SUB, br(212, 216, 68, 18), Body),
    item(
        PAGE_REMINDERS,
        ID_REM_WINDOW,
        R_REM_WINDOW.edit_inner(),
        Body,
    ),
    item(PAGE_REMINDERS, ID_REM_DAYS, R_REM_DAYS.edit_inner(), Body),
    item(PAGE_REMINDERS, ID_REM_S1, br(454, 212, 74, 26), Body),
    item(PAGE_REMINDERS, ID_REM_S2, br(536, 212, 100, 26), Body),
    item(PAGE_REMINDERS, ID_REM_S3, br(644, 212, 100, 26), Body),
    item(PAGE_REMINDERS, ID_SEC_REM, br(212, 284, 120, 18), Section),
    item(PAGE_REMINDERS, ID_REM_TOGGLE, R_REM_TOGGLE, Body),
    item(PAGE_REMINDERS, ID_REM_DEL, R_REM_DEL, Body),
    item(PAGE_REMINDERS, ID_REM_PRUNE, R_REM_PRUNE, Body),
    item(PAGE_REMINDERS, ID_REM_LIST, R_REM_LIST.list_inner(), Body),
    // Page 2: 外观与天气
    item(
        PAGE_APPEARANCE,
        ID_LBL_BUBBLE_SKIN,
        br(212, 58, 120, 18),
        Body,
    ),
    item(PAGE_APPEARANCE, ID_BUBBLE_SKIN, br(574, 53, 170, 26), Combo),
    item(
        PAGE_APPEARANCE,
        ID_MOONLIGHT_TINT,
        br(212, 94, 532, 26),
        Body,
    ),
    item(
        PAGE_APPEARANCE,
        ID_LBL_ACCESSORY,
        br(212, 140, 120, 18),
        Body,
    ),
    item(PAGE_APPEARANCE, ID_ACCESSORY, br(574, 135, 170, 26), Combo),
    item(
        PAGE_APPEARANCE,
        ID_LBL_SHADOW_STYLE,
        br(212, 181, 120, 18),
        Body,
    ),
    item(
        PAGE_APPEARANCE,
        ID_SHADOW_STYLE,
        br(554, 176, 190, 26),
        Segmented,
    ),
    item(
        PAGE_APPEARANCE,
        ID_LBL_WEATHER_MODE,
        br(212, 238, 120, 18),
        Body,
    ),
    item(
        PAGE_APPEARANCE,
        ID_WEATHER_MODE,
        br(528, 234, 216, 26),
        Segmented,
    ),
    item(
        PAGE_APPEARANCE,
        ID_LBL_WEATHER_MANUAL,
        br(212, 280, 120, 18),
        Body,
    ),
    item(
        PAGE_APPEARANCE,
        ID_WEATHER_MANUAL,
        br(574, 275, 170, 26),
        Combo,
    ),
    item(
        PAGE_APPEARANCE,
        ID_LBL_WEATHER_CITY,
        br(212, 322, 120, 18),
        Body,
    ),
    item(
        PAGE_APPEARANCE,
        ID_WEATHER_CITY,
        R_WEATHER_CITY.edit_inner(),
        Body,
    ),
    // Page 3: 声音与白噪音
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
    // Page 4: 对话与 Mod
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
    // Page 5: 高级与数据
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
];

fn control_visible(id: i32, scope: PageScope, active_page: usize, rem_mode: usize) -> bool {
    match scope {
        PageScope::Common => true,
        PageScope::Page(p) if p != active_page => false,
        PageScope::Page(_) => match id {
            ID_UNIT_EVERY | ID_UNIT_MIN | ID_REM_EVERY | ID_REM_WINDOW => rem_mode == 0,
            ID_LBL_REM_AT | ID_REM_AT => rem_mode != 0,
            ID_REM_DAYS => rem_mode == 1,
            ID_LBL_REM_SUB | ID_REM_S1 | ID_REM_S2 | ID_REM_S3 => rem_mode != 2,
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
