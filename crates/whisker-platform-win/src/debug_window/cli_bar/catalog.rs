//! 调试窗口 Card 10 控件 ID、快捷命令/微动作目录表、逻辑几何与防重叠单测。

use super::super::paint::{CLI_CARD_Y, CLI_INNER_X, LRect};

pub(in crate::debug_window) const ID_CLI_BTN_BASE: i32 = 4500;
pub(in crate::debug_window) const ID_CLI_SAY_EDIT: i32 = 4520;
pub(in crate::debug_window) const ID_CLI_SAY_BTN: i32 = 4521;
pub(in crate::debug_window) const ID_CLI_MICRO_COMBO: i32 = 4522;
pub(in crate::debug_window) const ID_CLI_MICRO_BTN: i32 = 4523;
pub(in crate::debug_window) const ID_CLI_INST_EDIT: i32 = 4524;
pub(in crate::debug_window) const ID_CLI_INST_START: i32 = 4525;
pub(in crate::debug_window) const ID_CLI_INST_STOP: i32 = 4526;
pub(in crate::debug_window) const ID_CLI_REPLAY_EDIT: i32 = 4527;
pub(in crate::debug_window) const ID_CLI_REPLAY_BTN: i32 = 4528;
pub(in crate::debug_window) const ID_CLI_SAY_KIND_COMBO: i32 = 4529;
pub(in crate::debug_window) const ID_CLI_REPLAY_BROWSE: i32 = 4530;

pub(super) const CLI_ROW1_Y: i32 = CLI_CARD_Y + 32;
pub(super) const CLI_ROW2_Y: i32 = CLI_CARD_Y + 60;
pub(super) const CLI_ROW3_Y: i32 = CLI_CARD_Y + 88;

pub(super) const SIMPLE_BTNS: [(&str, i32, i32); 8] = [
    ("doctor", CLI_INNER_X, 74),
    ("usage --summary", 104, 124),
    ("dump-terrain", 234, 102),
    ("导出 SVG", 342, 78),
    ("mod reload", 426, 92),
    ("llm ping", 524, 80),
    ("sim-onboard --replay", 610, 146),
    ("usage --tokens", 762, 124),
];

pub(super) const SAY_KINDS: [(&str, &str); 3] = [
    ("普通", "passive"),
    ("互动", "interactive"),
    ("确认", "ack"),
];

/// 与 `whisker_core::behavior::MicroId` 对齐的微动作白名单。
pub(super) const MICRO_IDS: [&str; 27] = [
    "ear_twitch",
    "scruff_struggle",
    "held_curl",
    "sneeze",
    "stumble",
    "tail_glance",
    "dream_kick",
    "keyboard_mash",
    "groom_pause",
    "ledge_dangle",
    "head_tilt",
    "slow_blink",
    "paw_shake",
    "ear_flatten",
    "tail_wrap",
    "nose_lick",
    "back_ripple",
    "loaf_tuck",
    "whisker_splay",
    "chirp_chatter",
    "cheek_rub",
    "tail_tip_flick",
    "ear_swivel",
    "paw_tuck_shift",
    "chin_stretch",
    "nose_twitch",
    "shoulder_roll",
];

pub(super) const R_SAY_EDIT: LRect = LRect::new(CLI_INNER_X, CLI_ROW2_Y + 1, 136, 22);
pub(super) const R_SAY_KIND_COMBO: LRect = LRect::new(164, CLI_ROW2_Y + 1, 70, 22);
pub(super) const R_MICRO_COMBO: LRect = LRect::new(314, CLI_ROW2_Y + 1, 126, 22);
pub(super) const R_INST_EDIT: LRect = LRect::new(528, CLI_ROW2_Y + 1, 154, 22);
pub(super) const R_REPLAY_EDIT: LRect = LRect::new(82, CLI_ROW3_Y + 1, 630, 22);

/// Card 11 中需要绘制圆角描边与焦点环的 3 个输入框逻辑外框。
pub(in crate::debug_window) const CLI_EDIT_RECTS: [(i32, LRect); 3] = [
    (ID_CLI_SAY_EDIT, R_SAY_EDIT),
    (ID_CLI_INST_EDIT, R_INST_EDIT),
    (ID_CLI_REPLAY_EDIT, R_REPLAY_EDIT),
];

#[cfg(test)]
pub(in crate::debug_window) const CLI_BUTTON_RECTS: [(&str, LRect); 14] = [
    ("doctor", LRect::new(CLI_INNER_X, CLI_ROW1_Y, 74, 24)),
    ("usage --summary", LRect::new(104, CLI_ROW1_Y, 124, 24)),
    ("dump-terrain", LRect::new(234, CLI_ROW1_Y, 102, 24)),
    ("导出 SVG", LRect::new(342, CLI_ROW1_Y, 78, 24)),
    ("mod reload", LRect::new(426, CLI_ROW1_Y, 92, 24)),
    ("llm ping", LRect::new(524, CLI_ROW1_Y, 80, 24)),
    ("sim-onboard --replay", LRect::new(610, CLI_ROW1_Y, 146, 24)),
    ("usage --tokens", LRect::new(762, CLI_ROW1_Y, 124, 24)),
    ("sim-say", LRect::new(238, CLI_ROW2_Y, 68, 24)),
    ("sim-micro", LRect::new(444, CLI_ROW2_Y, 76, 24)),
    ("instance start", LRect::new(688, CLI_ROW2_Y, 96, 24)),
    ("instance stop", LRect::new(790, CLI_ROW2_Y, 96, 24)),
    ("浏览…", LRect::new(718, CLI_ROW3_Y, 70, 24)),
    ("replay", LRect::new(794, CLI_ROW3_Y, 92, 24)),
];

pub(in crate::debug_window) fn is_cli_edit_id(id: i32) -> bool {
    CLI_EDIT_RECTS.iter().any(|&(cid, _)| cid == id)
}

pub(in crate::debug_window) fn cli_edit_rect(id: i32) -> Option<LRect> {
    CLI_EDIT_RECTS
        .iter()
        .find_map(|&(cid, r)| (cid == id).then_some(r))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn overlaps(a: LRect, b: LRect) -> bool {
        a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
    }

    #[test]
    fn cli_bar_buttons_do_not_overlap_each_other() {
        assert_eq!(CLI_BUTTON_RECTS.len(), 14);
        for (i, &(la, a)) in CLI_BUTTON_RECTS.iter().enumerate() {
            assert!(a.w > 0 && a.h > 0, "按钮「{la}」宽高必须为正");
            for &(lb, b) in &CLI_BUTTON_RECTS[i + 1..] {
                assert!(!overlaps(a, b), "按钮「{la}」与「{lb}」重叠");
            }
        }
    }

    #[test]
    fn cli_bar_buttons_and_edits_do_not_overlap() {
        for &(eid, e) in &CLI_EDIT_RECTS {
            assert!(e.w > 0 && e.h > 0, "输入框 {eid} 宽高必须为正");
            for &(la, a) in &CLI_BUTTON_RECTS {
                assert!(!overlaps(a, e), "按钮「{la}」与输入框 {eid} 重叠");
            }
        }
    }

    #[test]
    fn cli_bar_simple_buttons_match_rect_table() {
        assert_eq!(
            CLI_BUTTON_RECTS[..SIMPLE_BTNS.len()].len(),
            SIMPLE_BTNS.len()
        );
        for (&(label, x, w), &(r_label, r)) in SIMPLE_BTNS.iter().zip(&CLI_BUTTON_RECTS) {
            assert_eq!(r_label, label);
            assert_eq!(r.x, x, "按钮「{label}」x 坐标漂移");
            assert_eq!(r.y, CLI_ROW1_Y, "按钮「{label}」y 坐标漂移");
            assert_eq!(r.w, w, "按钮「{label}」宽度漂移");
            assert_eq!(r.h, 24, "按钮「{label}」高度漂移");
        }
    }

    #[test]
    fn cli_bar_edits_have_unique_ids_and_do_not_overlap() {
        for (i, &(id_a, a)) in CLI_EDIT_RECTS.iter().enumerate() {
            for &(id_b, b) in &CLI_EDIT_RECTS[i + 1..] {
                assert_ne!(id_a, id_b, "输入框控件 ID 重复：{id_a}");
                assert!(!overlaps(a, b), "输入框 {id_a} 与 {id_b} 重叠");
            }
        }
    }

    #[test]
    fn cli_bar_combos_are_valid_and_do_not_overlap() {
        let combos = [
            ("sim-say 档位", R_SAY_KIND_COMBO),
            ("sim-micro 动作", R_MICRO_COMBO),
        ];
        for (i, &(la, a)) in combos.iter().enumerate() {
            assert!(a.w > 0 && a.h > 0, "下拉「{la}」宽高必须为正");
            for &(lb, b) in &combos[i + 1..] {
                assert!(!overlaps(a, b), "下拉「{la}」与「{lb}」重叠");
            }
            for &(btn, r) in &CLI_BUTTON_RECTS {
                assert!(!overlaps(a, r), "下拉「{la}」与按钮「{btn}」重叠");
            }
            for &(eid, r) in &CLI_EDIT_RECTS {
                assert!(!overlaps(a, r), "下拉「{la}」与输入框 {eid} 重叠");
            }
        }
    }
}
