//! 「我的猫咪」专属口头禅（ID-78）里程碑彩蛋卡片控件填充。

use whisker_platform::pet_profile::{PetProfileView, derive_milestone_egg_display_from_profile};
use windows::Win32::Foundation::{HINSTANCE, HWND};
use windows::Win32::UI::WindowsAndMessaging::{WINDOW_STYLE, WS_CHILD, WS_VISIBLE};

use crate::ui::{ChildSpec, spawn_child};

use super::layout::{
    BoxRect, FontHandles, ID_SEC_EGGS, ID_VAL_EGGS, R_SEC_EGGS, R_VAL_EGGS, SS_ENDELLIPSIS_VAL,
    SS_NOPREFIX_VAL,
};

/// 创建「专属口头禅（已解锁 X/5）」分区标题与正文静态文本框。
pub(super) unsafe fn populate_eggs_card(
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
    let display = derive_milestone_egg_display_from_profile(&view.badges, &view.pedometer_summary);
    let st_line = WS_CHILD.0 | WS_VISIBLE.0 | SS_NOPREFIX_VAL | SS_ENDELLIPSIS_VAL;
    let st_wrap = WS_CHILD.0 | WS_VISIBLE.0 | SS_NOPREFIX_VAL;
    let title = display.section_title();
    let body = display.body_text();
    make(&title, st_line, R_SEC_EGGS, fonts.section, ID_SEC_EGGS);
    make(&body, st_wrap, R_VAL_EGGS, fonts.caption, ID_VAL_EGGS);
}
