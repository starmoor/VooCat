//! 设置面板子控件 `WM_DPICHANGED` 重排表、DPI 布局刷新与防重叠单元测试。

use crate::ui::{move_child, segmented, set_child_font};

use super::super::*;
use super::{
    BoxRect, FontHandles, R_BASE_URL, R_CAT_NAME, R_DATA_DIR, R_INST_LIST, R_KEY, R_MOD_LIST,
    R_MODEL, R_MODEL_PICK, R_POMO_BREAK, R_POMO_FOCUS, R_REM_AT, R_REM_DAYS, R_REM_DEL,
    R_REM_EVERY, R_REM_HINT, R_REM_LIST, R_REM_PRUNE, R_REM_TEXT, R_REM_TOGGLE, R_REM_WINDOW,
    R_VOLUME, br, rem_at_frame,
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
    (ID_SEC_LLM, br(22, 10, 120, 18), FontSlot::Section),
    (ID_LLM_ENABLED, br(30, 36, 136, 26), FontSlot::Body),
    (ID_LBL_PROVIDER, br(202, 40, 48, 18), FontSlot::Body),
    (ID_LLM_PROVIDER, br(254, 36, 264, 26), FontSlot::Segmented),
    (ID_LBL_MODEL, br(30, 77, 56, 18), FontSlot::Body),
    (ID_LLM_MODEL, R_MODEL.edit_inner(), FontSlot::Body),
    (ID_LLM_MODEL_PICK, R_MODEL_PICK, FontSlot::Body),
    (ID_LLM_MODEL_FETCH, br(448, 72, 70, 28), FontSlot::Body),
    (ID_LLM_MODEL_HINT, br(90, 102, 428, 16), FontSlot::Caption),
    (ID_LBL_BASE_URL, br(30, 133, 56, 18), FontSlot::Body),
    (ID_LLM_BASE_URL, R_BASE_URL.edit_inner(), FontSlot::Body),
    (ID_LBL_KEY, br(286, 133, 58, 18), FontSlot::Body),
    (ID_LLM_KEY, R_KEY.edit_inner(), FontSlot::Body),
    (ID_SEC_GENERAL, br(22, 174, 120, 18), FontSlot::Section),
    (ID_LBL_VOLUME, br(30, 209, 82, 18), FontSlot::Body),
    (ID_VOLUME, R_VOLUME.edit_inner(), FontSlot::Body),
    (ID_MUTED, br(202, 205, 86, 26), FontSlot::Body),
    (ID_AUTOSTART, br(358, 205, 160, 26), FontSlot::Body),
    (ID_LBL_WANDER, br(30, 252, 64, 18), FontSlot::Body),
    (ID_WANDER, br(206, 248, 312, 26), FontSlot::Segmented),
    (ID_DND, br(30, 287, 118, 26), FontSlot::Body),
    (ID_LBL_SHADOW_STYLE, br(202, 291, 60, 18), FontSlot::Body),
    (ID_SHADOW_STYLE, br(266, 287, 252, 26), FontSlot::Segmented),
    (ID_LBL_DATA_DIR, br(30, 329, 60, 18), FontSlot::Body),
    (ID_DATA_DIR, R_DATA_DIR.edit_inner(), FontSlot::Body),
    (ID_DATA_DIR_OPEN, br(344, 324, 84, 28), FontSlot::Body),
    (ID_DATA_DIR_CHANGE, br(434, 324, 84, 28), FontSlot::Body),
    (ID_DATA_DIR_HINT, br(30, 355, 488, 18), FontSlot::Caption),
    (ID_SEC_REM, br(22, 388, 120, 18), FontSlot::Section),
    (ID_REM_PRUNE, R_REM_PRUNE, FontSlot::Body),
    (ID_REM_LIST, R_REM_LIST.list_inner(), FontSlot::Body),
    (ID_REM_DEL, R_REM_DEL, FontSlot::Body),
    (ID_REM_TOGGLE, R_REM_TOGGLE, FontSlot::Body),
    (ID_REM_MODE, br(30, 484, 240, 26), FontSlot::Segmented),
    (ID_REM_HINT, R_REM_HINT, FontSlot::Caption),
    (ID_REM_TEXT, R_REM_TEXT.edit_inner(), FontSlot::Body),
    (ID_UNIT_EVERY, br(240, 523, 16, 18), FontSlot::Body),
    (ID_REM_EVERY, R_REM_EVERY.edit_inner(), FontSlot::Body),
    (ID_UNIT_MIN, br(308, 523, 16, 18), FontSlot::Body),
    (ID_REM_WINDOW, R_REM_WINDOW.edit_inner(), FontSlot::Body),
    (ID_REM_AT, R_REM_AT.edit_inner(), FontSlot::Body),
    (ID_REM_DAYS, R_REM_DAYS.edit_inner(), FontSlot::Body),
    (ID_REM_ADD, br(434, 518, 84, 28), FontSlot::Body),
    (ID_SEC_INST, br(22, 566, 120, 18), FontSlot::Section),
    (ID_INST_LIST, R_INST_LIST.list_inner(), FontSlot::Body),
    (ID_INST_NEW, br(434, 596, 84, 26), FontSlot::Body),
    (ID_INST_STOP, br(434, 627, 84, 26), FontSlot::Body),
    (ID_INST_DEL, br(434, 658, 84, 26), FontSlot::Body),
    (ID_LBL_CAT_NAME, br(30, 697, 40, 18), FontSlot::Body),
    (ID_CAT_NAME, R_CAT_NAME.edit_inner(), FontSlot::Body),
    (ID_INST_RENAME, br(434, 692, 84, 28), FontSlot::Body),
    (ID_SEC_MODS, br(554, 10, 160, 18), FontSlot::Section),
    (ID_MOD_LIST, R_MOD_LIST.list_inner(), FontSlot::Body),
    (ID_MOD_HINT, br(562, 360, 332, 36), FontSlot::Caption),
    (ID_MOD_TOGGLE, br(562, 402, 82, 28), FontSlot::Body),
    (ID_MOD_RELOAD, br(650, 402, 68, 28), FontSlot::Body),
    (ID_MOD_IMPORT, br(724, 402, 90, 28), FontSlot::Body),
    (ID_MOD_UNINSTALL, br(820, 402, 74, 28), FontSlot::Body),
    (ID_SEC_TOKEN, br(554, 452, 160, 18), FontSlot::Section),
    (ID_TOKEN_NOTE, br(562, 485, 264, 18), FontSlot::Caption),
    (ID_TOKEN_REFRESH, br(832, 482, 62, 24), FontSlot::Body),
    (ID_TOKEN_TEXT, br(562, 512, 332, 126), FontSlot::Caption),
    (ID_SEC_POMODORO, br(554, 660, 160, 18), FontSlot::Section),
    (ID_LBL_POMO_FOCUS, br(562, 696, 34, 18), FontSlot::Body),
    (ID_POMO_FOCUS, R_POMO_FOCUS.edit_inner(), FontSlot::Body),
    (ID_UNIT_POMO_FOCUS, br(660, 696, 34, 18), FontSlot::Body),
    (ID_LBL_POMO_BREAK, br(714, 696, 34, 18), FontSlot::Body),
    (ID_POMO_BREAK, R_POMO_BREAK.edit_inner(), FontSlot::Body),
    (ID_UNIT_POMO_BREAK, br(812, 696, 34, 18), FontSlot::Body),
    (ID_POMO_HINT, br(854, 696, 42, 18), FontSlot::Caption),
    (ID_CANCEL, br(738, 750, 80, 28), FontSlot::Body),
    (ID_SAVE, br(828, 750, 80, 28), FontSlot::Semibold),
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
            ID_LLM_ENABLED,
            ID_LLM_PROVIDER,
            ID_LLM_MODEL_PICK,
            ID_LLM_MODEL_FETCH,
            ID_MUTED,
            ID_AUTOSTART,
            ID_WANDER,
            ID_DND,
            ID_SHADOW_STYLE,
            ID_DATA_DIR_OPEN,
            ID_DATA_DIR_CHANGE,
            ID_REM_DEL,
            ID_REM_TOGGLE,
            ID_REM_MODE,
            ID_REM_ADD,
            ID_INST_NEW,
            ID_INST_STOP,
            ID_INST_DEL,
            ID_INST_RENAME,
            ID_MOD_TOGGLE,
            ID_MOD_RELOAD,
            ID_MOD_IMPORT,
            ID_MOD_UNINSTALL,
            ID_TOKEN_REFRESH,
        ];
        for id in card_ids {
            let (_, r, _) = LAYOUT_TABLE.iter().find(|(cid, _, _)| *cid == id).unwrap();
            assert_eq!(
                SurfaceRole::for_rect(r.x as f32, r.y as f32, r.w as f32, r.h as f32, &CARDS),
                SurfaceRole::Card,
                "设置面板卡片控件 {id} 必须落在分组卡片内"
            );
        }
        for id in [ID_REM_PRUNE, ID_CANCEL, ID_SAVE] {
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
    fn reminder_controls_fit_surfaces_and_avoid_overlaps() {
        let rem_card = CARDS[2].rect;
        for id in [ID_REM_HINT, ID_REM_TOGGLE, ID_REM_DEL] {
            let (_, r, _) = LAYOUT_TABLE.iter().find(|(cid, _, _)| *cid == id).unwrap();
            assert!(r.x as f32 >= rem_card.x && (r.x + r.w) as f32 <= rem_card.right());
            assert!(r.y as f32 >= rem_card.y && (r.y + r.h) as f32 <= rem_card.bottom());
        }
        let (_, prune, _) = LAYOUT_TABLE
            .iter()
            .find(|(cid, _, _)| *cid == ID_REM_PRUNE)
            .unwrap();
        assert_eq!((prune.x, prune.y, prune.w, prune.h), (426, 381, 92, 24));
        for card in &CARDS {
            let cr = br(
                card.rect.x as i32,
                card.rect.y as i32,
                card.rect.w as i32,
                card.rect.h as i32,
            );
            assert!(!rects_overlap(*prune, cr), "ID_REM_PRUNE 不得侵入分组卡片");
        }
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
            let visible_frames: Vec<(i32, BoxRect)> = INPUT_FRAMES
                .iter()
                .filter(|&&(id, _)| visible_input_frame(id, rem_mode))
                .map(|&(id, r)| (id, input_frame_for_mode(id, r, rem_mode)))
                .collect();
            for target in [ID_REM_HINT, ID_REM_TOGGLE, ID_REM_PRUNE, ID_REM_DAYS] {
                let Some(&(_, tr)) = visible_layout.iter().find(|&&(id, _)| id == target) else {
                    continue;
                };
                for &(id, r) in &visible_layout {
                    if id != target {
                        assert!(
                            !rects_overlap(tr, r),
                            "mode={rem_mode}: 控件 {target} 与 {id} 重叠"
                        );
                    }
                }
                for &(id, r) in &visible_frames {
                    if id != target {
                        assert!(
                            !rects_overlap(tr, r),
                            "mode={rem_mode}: 控件 {target} 与外框 {id} 重叠"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn pomodoro_controls_fit_card_and_do_not_overlap() {
        let pomo_card = CARDS[6].rect;
        let ids = [
            ID_LBL_POMO_FOCUS,
            ID_POMO_FOCUS,
            ID_UNIT_POMO_FOCUS,
            ID_LBL_POMO_BREAK,
            ID_POMO_BREAK,
            ID_UNIT_POMO_BREAK,
            ID_POMO_HINT,
        ];
        let rects: Vec<(i32, BoxRect)> = ids
            .into_iter()
            .map(|id| {
                let r = match id {
                    ID_POMO_FOCUS => R_POMO_FOCUS,
                    ID_POMO_BREAK => R_POMO_BREAK,
                    _ => {
                        LAYOUT_TABLE
                            .iter()
                            .find(|(cid, _, _)| *cid == id)
                            .unwrap()
                            .1
                    }
                };
                assert!(r.x as f32 >= pomo_card.x && (r.x + r.w) as f32 <= pomo_card.right());
                assert!(r.y as f32 >= pomo_card.y && (r.y + r.h) as f32 <= pomo_card.bottom());
                (id, r)
            })
            .collect();
        for (i, &(id_a, a)) in rects.iter().enumerate() {
            for &(id_b, b) in &rects[i + 1..] {
                assert!(!rects_overlap(a, b), "番茄钟控件 {id_a} 与 {id_b} 重叠");
            }
        }
    }
}
