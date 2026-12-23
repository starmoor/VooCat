//! 「我的猫咪」对话性格倾向卡片控件填充（粘人度 / 傲娇度 / 话痨度三档胶囊分段控件）。

use whisker_platform::pet_profile::PetProfileView;
use windows::Win32::Foundation::{HINSTANCE, HWND};
use windows::Win32::UI::WindowsAndMessaging::{WINDOW_STYLE, WS_CHILD, WS_VISIBLE};

use crate::ui::{
    ChildSpec, SurfaceRole,
    segmented::{self, SegmentedSpec},
    spawn_child,
};

use super::layout::{
    BoxRect, FontHandles, ID_LBL_CHAT, ID_LBL_CLING, ID_LBL_TSUN, ID_SEC_PERSONALITY, ID_SEG_CHAT,
    ID_SEG_CLING, ID_SEG_TSUN, R_LBL_CHAT, R_LBL_CLING, R_LBL_TSUN, R_SEC_PERSONALITY, R_SEG_CHAT,
    R_SEG_CLING, R_SEG_TSUN, SS_ENDELLIPSIS_VAL, SS_NOPREFIX_VAL,
};

const TIER_LABELS: [&str; 3] = ["低", "中", "高"];

/// 将 0..=100 连续性格值映射为三档分段索引（0=低, 1=中, 2=高）。
pub(super) const fn trait_to_tier(value: u8) -> usize {
    if value <= 33 {
        0
    } else if value <= 66 {
        1
    } else {
        2
    }
}

/// 将三档分段索引映射回代表性格数值；若用户未改动档位则保留原始精细数值。
pub(super) const fn resolve_tier_value(initial: u8, selected_tier: usize) -> u8 {
    if selected_tier == trait_to_tier(initial) {
        return initial;
    }
    match selected_tier {
        0 => 20,
        1 => 50,
        _ => 80,
    }
}

/// 创建「对话性格倾向」卡片标题与粘人/傲娇/话痨三组三档胶囊控件。
pub(super) unsafe fn populate_personality_card(
    hwnd: HWND,
    inst: HINSTANCE,
    dpi: i32,
    fonts: FontHandles,
    view: &PetProfileView,
) {
    let make = |text: &str, style: u32, r: BoxRect, font, id: i32| unsafe {
        spawn_child(
            hwnd,
            inst,
            font,
            dpi,
            &ChildSpec {
                class: "STATIC",
                text,
                style: WINDOW_STYLE(style),
                x: r.x,
                y: r.y,
                w: r.w,
                h: r.h,
                id,
            },
        )
    };
    let st_line = WS_CHILD.0 | WS_VISIBLE.0 | SS_NOPREFIX_VAL | SS_ENDELLIPSIS_VAL;

    make(
        "对话性格倾向",
        st_line,
        R_SEC_PERSONALITY,
        fonts.section,
        ID_SEC_PERSONALITY,
    );
    let seg_fonts = (fonts.body, fonts.semibold);
    let traits = [
        (
            "粘人度",
            R_LBL_CLING,
            ID_LBL_CLING,
            R_SEG_CLING,
            ID_SEG_CLING,
            view.personality_clinginess,
        ),
        (
            "傲娇度",
            R_LBL_TSUN,
            ID_LBL_TSUN,
            R_SEG_TSUN,
            ID_SEG_TSUN,
            view.personality_tsundere,
        ),
        (
            "话痨度",
            R_LBL_CHAT,
            ID_LBL_CHAT,
            R_SEG_CHAT,
            ID_SEG_CHAT,
            view.personality_chattiness,
        ),
    ];
    for (label, lbl_rect, lbl_id, seg_rect, seg_id, val) in traits {
        make(label, st_line, lbl_rect, fonts.body, lbl_id);
        let spec = SegmentedSpec {
            labels: &TIER_LABELS,
            selected: trait_to_tier(val),
            bg: SurfaceRole::Card,
            x: seg_rect.x,
            y: seg_rect.y,
            w: seg_rect.w,
            h: seg_rect.h,
            id: seg_id,
        };
        unsafe {
            let _ = segmented::create_segmented(hwnd, inst, seg_fonts, dpi, &spec);
        }
    }
}
