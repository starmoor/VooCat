//! 设置面板子控件 `WM_DPICHANGED` 重排表、DPI 布局刷新与防重叠单元测试。

use crate::ui::{move_child, segmented, set_child_font};

use super::super::*;
use super::{
    BoxRect, FontHandles, R_AMBIENT_VOL, R_BASE_URL, R_CAT_NAME, R_DATA_DIR, R_INST_LIST, R_KEY,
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
}

const LAYOUT_TABLE: &[(i32, BoxRect, FontSlot)] = &[
    // 1. 陪伴与行为
    (ID_SEC_COMPANION, br(22, 8, 160, 18), FontSlot::Section),
    (ID_LBL_WANDER, br(28, 40, 56, 18), FontSlot::Body),
    (ID_WANDER, br(88, 36, 200, 26), FontSlot::Segmented),
    (ID_DND, br(302, 36, 108, 26), FontSlot::Body),
    (ID_AUTOSTART, br(418, 36, 122, 26), FontSlot::Body),
    (ID_LBL_POMO_FOCUS, br(28, 80, 68, 18), FontSlot::Body),
    (ID_POMO_FOCUS, R_POMO_FOCUS.edit_inner(), FontSlot::Body),
    (ID_UNIT_POMO_FOCUS, br(152, 80, 28, 18), FontSlot::Body),
    (ID_LBL_POMO_BREAK, br(192, 80, 32, 18), FontSlot::Body),
    (ID_POMO_BREAK, R_POMO_BREAK.edit_inner(), FontSlot::Body),
    (ID_UNIT_POMO_BREAK, br(280, 80, 28, 18), FontSlot::Body),
    (ID_POMO_HINT, br(316, 80, 100, 18), FontSlot::Caption),
    (ID_SEC_REM, br(28, 114, 80, 18), FontSlot::Section),
    (ID_REM_PRUNE, R_REM_PRUNE, FontSlot::Body),
    (ID_REM_LIST, R_REM_LIST.list_inner(), FontSlot::Body),
    (ID_REM_DEL, R_REM_DEL, FontSlot::Body),
    (ID_REM_TOGGLE, R_REM_TOGGLE, FontSlot::Body),
    (ID_REM_MODE, br(28, 194, 224, 24), FontSlot::Segmented),
    (ID_REM_HINT, R_REM_HINT, FontSlot::Caption),
    (ID_REM_TEXT, R_REM_TEXT.edit_inner(), FontSlot::Body),
    (ID_UNIT_EVERY, br(234, 226, 16, 18), FontSlot::Body),
    (ID_REM_EVERY, R_REM_EVERY.edit_inner(), FontSlot::Body),
    (ID_UNIT_MIN, br(300, 226, 16, 18), FontSlot::Body),
    (ID_REM_WINDOW, R_REM_WINDOW.edit_inner(), FontSlot::Body),
    (ID_REM_AT, R_REM_AT.edit_inner(), FontSlot::Body),
    (ID_REM_DAYS, R_REM_DAYS.edit_inner(), FontSlot::Body),
    (ID_REM_ADD, br(448, 222, 92, 26), FontSlot::Body),
    (ID_SEC_INST, br(28, 262, 80, 18), FontSlot::Section),
    (ID_INST_LIST, R_INST_LIST.list_inner(), FontSlot::Body),
    (ID_INST_NEW, br(448, 284, 92, 20), FontSlot::Body),
    (ID_INST_STOP, br(448, 307, 92, 20), FontSlot::Body),
    (ID_INST_DEL, br(448, 330, 92, 20), FontSlot::Body),
    (ID_LBL_CAT_NAME, br(28, 360, 36, 18), FontSlot::Body),
    (ID_CAT_NAME, R_CAT_NAME.edit_inner(), FontSlot::Body),
    (ID_INST_RENAME, br(448, 356, 92, 26), FontSlot::Body),
    // 2. 外观、天气与声音
    (ID_SEC_APPEARANCE, br(22, 398, 160, 18), FontSlot::Section),
    (ID_LBL_BUBBLE_SKIN, br(28, 434, 56, 18), FontSlot::Body),
    (ID_BUBBLE_SKIN, br(88, 430, 240, 26), FontSlot::Segmented),
    (ID_MOONLIGHT_TINT, br(342, 430, 198, 26), FontSlot::Body),
    (ID_LBL_ACCESSORY, br(28, 476, 56, 18), FontSlot::Body),
    (ID_ACCESSORY, br(88, 472, 452, 26), FontSlot::Segmented),
    (ID_LBL_SHADOW_STYLE, br(28, 518, 56, 18), FontSlot::Body),
    (ID_SHADOW_STYLE, br(88, 514, 184, 26), FontSlot::Segmented),
    (ID_LBL_WEATHER_MODE, br(284, 518, 56, 18), FontSlot::Body),
    (ID_WEATHER_MODE, br(344, 514, 196, 26), FontSlot::Segmented),
    (ID_LBL_WEATHER_MANUAL, br(28, 560, 56, 18), FontSlot::Body),
    (ID_WEATHER_MANUAL, br(88, 556, 230, 26), FontSlot::Segmented),
    (ID_LBL_WEATHER_CITY, br(326, 560, 32, 18), FontSlot::Body),
    (ID_WEATHER_CITY, R_WEATHER_CITY.edit_inner(), FontSlot::Body),
    (ID_LBL_VOLUME, br(28, 602, 56, 18), FontSlot::Body),
    (ID_VOLUME, R_VOLUME.edit_inner(), FontSlot::Body),
    (ID_MUTED, br(144, 598, 72, 26), FontSlot::Body),
    (ID_LBL_AMBIENT_SOUND, br(224, 602, 46, 18), FontSlot::Body),
    (ID_AMBIENT_SOUND, br(274, 598, 266, 26), FontSlot::Segmented),
    (ID_LBL_AMBIENT_VOL, br(28, 644, 72, 18), FontSlot::Body),
    (ID_AMBIENT_VOL, R_AMBIENT_VOL.edit_inner(), FontSlot::Body),
    (
        ID_AMBIENT_FOLLOW_POMO,
        br(166, 640, 210, 26),
        FontSlot::Body,
    ),
    // 3. 对话、Mod 与高级
    (ID_SEC_LLM, br(574, 8, 180, 18), FontSlot::Section),
    (ID_LLM_ENABLED, br(580, 36, 114, 26), FontSlot::Body),
    (ID_LBL_PROVIDER, br(698, 40, 42, 18), FontSlot::Body),
    (ID_LLM_PROVIDER, br(742, 36, 170, 26), FontSlot::Segmented),
    (ID_LBL_MODEL, br(580, 74, 42, 18), FontSlot::Body),
    (ID_LLM_MODEL, R_MODEL.edit_inner(), FontSlot::Body),
    (ID_LLM_MODEL_PICK, R_MODEL_PICK, FontSlot::Body),
    (ID_LLM_MODEL_FETCH, br(854, 70, 58, 26), FontSlot::Body),
    (ID_LLM_MODEL_HINT, br(626, 98, 286, 16), FontSlot::Caption),
    (ID_LBL_BASE_URL, br(580, 122, 54, 18), FontSlot::Body),
    (ID_LLM_BASE_URL, R_BASE_URL.edit_inner(), FontSlot::Body),
    (ID_LBL_KEY, br(580, 156, 54, 18), FontSlot::Body),
    (ID_LLM_KEY, R_KEY.edit_inner(), FontSlot::Body),
    (ID_SEC_MODS, br(580, 196, 120, 18), FontSlot::Section),
    (ID_MOD_LIST, R_MOD_LIST.list_inner(), FontSlot::Body),
    (ID_MOD_HINT, br(580, 348, 332, 28), FontSlot::Caption),
    (ID_MOD_TOGGLE, br(580, 380, 76, 26), FontSlot::Body),
    (ID_MOD_RELOAD, br(662, 380, 68, 26), FontSlot::Body),
    (ID_MOD_IMPORT, br(736, 380, 96, 26), FontSlot::Body),
    (ID_MOD_UNINSTALL, br(838, 380, 74, 26), FontSlot::Body),
    (ID_SEC_TOKEN, br(580, 424, 100, 18), FontSlot::Section),
    (ID_TOKEN_NOTE, br(660, 425, 184, 16), FontSlot::Caption),
    (ID_TOKEN_REFRESH, br(850, 421, 62, 24), FontSlot::Body),
    (ID_TOKEN_TEXT, br(580, 450, 332, 96), FontSlot::Caption),
    (ID_LBL_DATA_DIR, br(580, 566, 56, 18), FontSlot::Body),
    (ID_DATA_DIR, R_DATA_DIR.edit_inner(), FontSlot::Body),
    (ID_DATA_DIR_OPEN, br(790, 562, 58, 26), FontSlot::Body),
    (ID_DATA_DIR_CHANGE, br(852, 562, 60, 26), FontSlot::Body),
    (ID_DATA_DIR_HINT, br(580, 592, 332, 28), FontSlot::Caption),
    (ID_SHOW_DEBUG_MENU, br(580, 634, 332, 26), FontSlot::Body),
    // 底部操作栏
    (ID_CANCEL, br(756, 700, 80, 28), FontSlot::Body),
    (ID_SAVE, br(844, 700, 80, 28), FontSlot::Semibold),
];

/// 在 `WM_DPICHANGED` 时按新 DPI 与当前提醒模式重排全部子控件并切换字体，保留所有已输入内容与选项。
pub(in crate::settings_dialog) unsafe fn apply_layout(
    hwnd: HWND,
    dpi: i32,
    fonts: FontHandles,
    rem_mode: usize,
) {
    for &(id, base_r, slot) in LAYOUT_TABLE {
        let r = if id == ID_REM_AT {
            rem_at_frame(rem_mode).edit_inner()
        } else {
            base_r
        };
        let Ok(ctrl) = (unsafe { GetDlgItem(Some(hwnd), id) }) else {
            continue;
        };
        unsafe {
            match slot {
                FontSlot::Body => set_child_font(ctrl, fonts.body),
                FontSlot::Semibold => set_child_font(ctrl, fonts.semibold),
                FontSlot::Section => set_child_font(ctrl, fonts.section),
                FontSlot::Caption => set_child_font(ctrl, fonts.caption),
                FontSlot::Segmented => {
                    segmented::update_style(ctrl, (fonts.body, fonts.semibold), dpi)
                }
            }
            move_child(ctrl, dpi, r.x, r.y, r.w, r.h);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{CARDS, INPUT_FRAMES, input_frame_for_mode, visible_input_frame};
    use super::*;
    use crate::ui::SurfaceRole;

    #[test]
    fn settings_owner_draw_controls_match_card_and_window_surfaces() {
        let card_ids = [
            ID_WANDER,
            ID_DND,
            ID_AUTOSTART,
            ID_REM_PRUNE,
            ID_REM_DEL,
            ID_REM_TOGGLE,
            ID_REM_MODE,
            ID_REM_ADD,
            ID_INST_NEW,
            ID_INST_STOP,
            ID_INST_DEL,
            ID_INST_RENAME,
            ID_BUBBLE_SKIN,
            ID_MOONLIGHT_TINT,
            ID_ACCESSORY,
            ID_SHADOW_STYLE,
            ID_WEATHER_MODE,
            ID_WEATHER_MANUAL,
            ID_MUTED,
            ID_AMBIENT_SOUND,
            ID_AMBIENT_FOLLOW_POMO,
            ID_LLM_ENABLED,
            ID_LLM_PROVIDER,
            ID_LLM_MODEL_PICK,
            ID_LLM_MODEL_FETCH,
            ID_MOD_TOGGLE,
            ID_MOD_RELOAD,
            ID_MOD_IMPORT,
            ID_MOD_UNINSTALL,
            ID_TOKEN_REFRESH,
            ID_DATA_DIR_OPEN,
            ID_DATA_DIR_CHANGE,
            ID_SHOW_DEBUG_MENU,
        ];
        for id in card_ids {
            let (_, r, _) = LAYOUT_TABLE.iter().find(|(cid, _, _)| *cid == id).unwrap();
            assert_eq!(
                SurfaceRole::for_rect(r.x as f32, r.y as f32, r.w as f32, r.h as f32, &CARDS),
                SurfaceRole::Card,
                "设置面板卡片控件 {id} 必须落在分组卡片内"
            );
        }
        for id in [ID_CANCEL, ID_SAVE] {
            let (_, r, _) = LAYOUT_TABLE.iter().find(|(cid, _, _)| *cid == id).unwrap();
            assert_eq!(
                SurfaceRole::for_rect(r.x as f32, r.y as f32, r.w as f32, r.h as f32, &CARDS),
                SurfaceRole::Window,
                "设置面板窗口底板按钮 {id} 必须落在窗口底板上"
            );
        }
    }

    fn rects_overlap(a: BoxRect, b: BoxRect) -> bool {
        a.x < b.x + b.w && a.x + a.w > b.x && a.y < b.y + b.h && a.y + a.h > b.y
    }

    fn visible_in_mode(id: i32, rem_mode: usize) -> bool {
        match id {
            ID_UNIT_EVERY | ID_UNIT_MIN => rem_mode == 0,
            _ => visible_input_frame(id, rem_mode),
        }
    }

    #[test]
    fn all_visible_controls_avoid_overlaps_across_reminder_modes() {
        for rem_mode in 0..=2 {
            let visible_layout: Vec<(i32, BoxRect)> = LAYOUT_TABLE
                .iter()
                .filter(|&&(id, _, _)| visible_in_mode(id, rem_mode))
                .map(|&(id, r, _)| {
                    let r = if id == ID_REM_AT {
                        rem_at_frame(rem_mode).edit_inner()
                    } else {
                        r
                    };
                    (id, r)
                })
                .collect();
            for (i, &(id_a, a)) in visible_layout.iter().enumerate() {
                for &(id_b, b) in &visible_layout[i + 1..] {
                    assert!(
                        !rects_overlap(a, b),
                        "mode={rem_mode}: 控件 {id_a} 与 {id_b} 重叠"
                    );
                }
            }
            let visible_frames: Vec<(i32, BoxRect)> = INPUT_FRAMES
                .iter()
                .filter(|&&(id, _)| visible_input_frame(id, rem_mode))
                .map(|&(id, r)| (id, input_frame_for_mode(id, r, rem_mode)))
                .collect();
            for (i, &(id_a, a)) in visible_frames.iter().enumerate() {
                for &(id_b, b) in &visible_frames[i + 1..] {
                    assert!(
                        !rects_overlap(a, b),
                        "mode={rem_mode}: 输入外框 {id_a} 与 {id_b} 重叠"
                    );
                }
            }
        }
    }
}
