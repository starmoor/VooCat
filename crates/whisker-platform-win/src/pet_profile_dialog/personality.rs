//! 「我的猫咪」对话性格倾向卡片控件填充（粘人度 / 傲娇度 / 话痨度，0-100）。

use whisker_platform::pet_profile::PetProfileView;
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    ES_AUTOHSCROLL, SendMessageW, WINDOW_STYLE, WS_CHILD, WS_TABSTOP, WS_VISIBLE,
};

use crate::ui::{ChildSpec, set_cue_banner, spawn_child};

use super::layout::{
    BoxRect, EM_SETLIMITTEXT, FontHandles, ID_EDIT_CHAT, ID_EDIT_CLING, ID_EDIT_TSUN,
    ID_LBL_BADGES, ID_LBL_CHAT, ID_LBL_CLING, ID_LBL_TSUN, ID_SEC_PERSONALITY, ID_VAL_BADGES,
    R_CHAT, R_CLING, R_LBL_BADGES, R_LBL_CHAT, R_LBL_CLING, R_LBL_TSUN, R_SEC_PERSONALITY, R_TSUN,
    R_VAL_BADGES, SS_ENDELLIPSIS_VAL, SS_NOPREFIX_VAL,
};

/// 创建「对话性格倾向（0-100）」卡片标题与粘人/傲娇/话痨三个数值输入框。
pub(super) unsafe fn populate_personality_card(
    hwnd: HWND,
    inst: HINSTANCE,
    dpi: i32,
    fonts: FontHandles,
    view: &PetProfileView,
) {
    let make = |class, text: &str, style: u32, r: BoxRect, font, id: i32| unsafe {
        spawn_child(
            hwnd,
            inst,
            font,
            dpi,
            &ChildSpec {
                class,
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
    let edit_style = WS_CHILD.0 | WS_VISIBLE.0 | WS_TABSTOP.0 | ES_AUTOHSCROLL as u32;

    make(
        "STATIC",
        "成就徽章",
        st_line,
        R_LBL_BADGES,
        fonts.caption,
        ID_LBL_BADGES,
    );
    let badges_text = whisker_platform::pet_profile::format_badges_summary(&view.badges);
    make(
        "STATIC",
        &badges_text,
        st_line,
        R_VAL_BADGES,
        fonts.body,
        ID_VAL_BADGES,
    );

    make(
        "STATIC",
        "对话性格倾向（0-100）",
        st_line,
        R_SEC_PERSONALITY,
        fonts.section,
        ID_SEC_PERSONALITY,
    );
    let traits = [
        (
            "粘人",
            R_LBL_CLING,
            ID_LBL_CLING,
            R_CLING,
            ID_EDIT_CLING,
            view.personality_clinginess,
        ),
        (
            "傲娇",
            R_LBL_TSUN,
            ID_LBL_TSUN,
            R_TSUN,
            ID_EDIT_TSUN,
            view.personality_tsundere,
        ),
        (
            "话痨",
            R_LBL_CHAT,
            ID_LBL_CHAT,
            R_CHAT,
            ID_EDIT_CHAT,
            view.personality_chattiness,
        ),
    ];
    for (label, lbl_rect, lbl_id, box_rect, edit_id, val) in traits {
        make("STATIC", label, st_line, lbl_rect, fonts.caption, lbl_id);
        let text = val.to_string();
        let edit = make(
            "EDIT",
            &text,
            edit_style,
            box_rect.edit_inner(),
            fonts.body,
            edit_id,
        );
        unsafe {
            set_cue_banner(edit, "0-100");
            SendMessageW(edit, EM_SETLIMITTEXT, Some(WPARAM(3)), Some(LPARAM(0)));
        }
    }
}
