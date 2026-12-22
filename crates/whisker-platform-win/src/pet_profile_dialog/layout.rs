//! 「我的猫咪」档案与成长卡片的 macOS 15 分组卡片逻辑布局、子控件创建与 DPI 重排。

use whisker_core::stats::{BREEDS, Breed};
use whisker_platform::pet_profile::{PetProfileView, format_age_with_stage};
use whisker_render::ui::{CardSpec, DividerSpec, InputSpec, controls::ButtonKind};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Gdi::HFONT;
use windows::Win32::UI::WindowsAndMessaging::{
    BS_OWNERDRAW, CBS_DROPDOWNLIST, ES_AUTOHSCROLL, GetDlgItem, IDCANCEL, IDOK, SendMessageW,
    WINDOW_STYLE, WS_CHILD, WS_TABSTOP, WS_VISIBLE, WS_VSCROLL,
};

use crate::{
    to_wide,
    ui::{
        ChildSpec, SurfaceRole, move_child, set_cue_banner, spawn_child,
        widgets::{self, WidgetKind},
    },
};

pub(super) const CLIENT_W: i32 = 460;
pub(super) const CLIENT_H: i32 = 814;

pub(super) const ID_NAME_EDIT: i32 = 4101;
pub(super) const ID_BREED_COMBO: i32 = 4102;
pub(super) const ID_AGE_EDIT: i32 = 4103;
pub(super) const ID_STAGE_LABEL: i32 = 4104;
pub(super) const ID_HINT_LABEL: i32 = 4105;
pub(super) const ID_MEM_LIST: i32 = 4106;
pub(super) const ID_MEM_INPUT: i32 = 4107;
pub(super) const ID_MEM_ADD: i32 = 4108;
pub(super) const ID_MEM_DEL: i32 = 4109;
pub(super) const ID_MEM_COUNT: i32 = 4110;
pub(super) const ID_EDIT_CLING: i32 = 4111;
pub(super) const ID_EDIT_TSUN: i32 = 4112;
pub(super) const ID_EDIT_CHAT: i32 = 4113;

const ID_SEC_BASE: i32 = 4120;
const ID_LBL_NAME: i32 = 4121;
const ID_LBL_BREED: i32 = 4122;
const ID_LBL_AGE: i32 = 4123;
const ID_SEC_GROWTH: i32 = 4124;
const ID_LBL_TRAIT: i32 = 4125;
const ID_VAL_TRAIT: i32 = 4126;
const ID_LBL_MOOD: i32 = 4127;
const ID_VAL_MOOD: i32 = 4128;
const ID_LBL_DAYS: i32 = 4129;
const ID_VAL_DAYS: i32 = 4130;
const ID_VAL_DAYS_NOTE: i32 = 4131;
const ID_LBL_TODAY: i32 = 4132;
const ID_VAL_TODAY: i32 = 4133;
pub(super) const ID_SEC_MEMORY: i32 = 4134;
pub(super) const ID_LBL_BADGES: i32 = 4135;
pub(super) const ID_VAL_BADGES: i32 = 4136;
pub(super) const ID_SEC_PERSONALITY: i32 = 4137;
pub(super) const ID_LBL_CLING: i32 = 4138;
pub(super) const ID_LBL_TSUN: i32 = 4139;
pub(super) const ID_LBL_CHAT: i32 = 4140;
pub(super) const ID_SEC_EGGS: i32 = 4141;
pub(super) const ID_VAL_EGGS: i32 = 4142;

const CB_ADDSTRING: u32 = 0x0143;
const CB_SETCURSEL: u32 = 0x014E;
pub(super) const LB_ADDSTRING: u32 = 0x0180;
pub(super) const LB_DELETESTRING: u32 = 0x0182;
pub(super) const LB_SETCURSEL: u32 = 0x0186;
pub(super) const LB_GETCURSEL: u32 = 0x0188;
pub(super) const EM_SETLIMITTEXT: u32 = 0x00C5;
pub(super) const SS_NOPREFIX_VAL: u32 = 0x0080;
pub(super) const SS_ENDELLIPSIS_VAL: u32 = 0x4000;

#[derive(Clone, Copy)]
pub(super) struct BoxRect {
    pub(super) x: i32,
    pub(super) y: i32,
    pub(super) w: i32,
    pub(super) h: i32,
}

impl BoxRect {
    const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }

    pub(super) const fn edit_inner(self) -> Self {
        Self::new(self.x + 7, self.y + 5, self.w - 14, self.h - 10)
    }

    pub(super) const fn list_inner(self) -> Self {
        Self::new(self.x + 4, self.y + 4, self.w - 8, self.h - 8)
    }

    pub(super) const fn to_input(self, focused: bool) -> InputSpec {
        InputSpec::new(
            self.x as f32,
            self.y as f32,
            self.w as f32,
            self.h as f32,
            focused,
            true,
        )
    }
}

pub(super) const CARDS: [CardSpec; 5] = [
    CardSpec::new(16.0, 28.0, 428.0, 140.0),
    CardSpec::new(16.0, 194.0, 428.0, 198.0),
    CardSpec::new(16.0, 418.0, 428.0, 48.0),
    CardSpec::new(16.0, 492.0, 428.0, 146.0),
    CardSpec::new(16.0, 668.0, 428.0, 88.0),
];

pub(super) const DIVIDERS: [DividerSpec; 8] = [
    DividerSpec {
        x0: 30.0,
        x1: 430.0,
        y: 74.0,
    },
    DividerSpec {
        x0: 30.0,
        x1: 430.0,
        y: 120.0,
    },
    DividerSpec {
        x0: 30.0,
        x1: 430.0,
        y: 230.0,
    },
    DividerSpec {
        x0: 30.0,
        x1: 430.0,
        y: 264.0,
    },
    DividerSpec {
        x0: 30.0,
        x1: 430.0,
        y: 314.0,
    },
    DividerSpec {
        x0: 30.0,
        x1: 430.0,
        y: 358.0,
    },
    DividerSpec {
        x0: 30.0,
        x1: 430.0,
        y: 574.0,
    },
    DividerSpec {
        x0: 16.0,
        x1: 444.0,
        y: 766.0,
    },
];

pub(super) const R_NAME: BoxRect = BoxRect::new(104, 38, 324, 26);
#[cfg(test)]
const R_BREED: BoxRect = BoxRect::new(104, 84, 324, 26);
pub(super) const R_AGE: BoxRect = BoxRect::new(104, 130, 74, 26);
pub(super) const R_STAGE: BoxRect = BoxRect::new(188, 134, 240, 18);
pub(super) const R_LBL_BADGES: BoxRect = BoxRect::new(30, 366, 72, 18);
pub(super) const R_VAL_BADGES: BoxRect = BoxRect::new(106, 366, 322, 18);
pub(super) const R_SEC_PERSONALITY: BoxRect = BoxRect::new(20, 398, 240, 18);
pub(super) const R_LBL_CLING: BoxRect = BoxRect::new(30, 433, 36, 18);
pub(super) const R_CLING: BoxRect = BoxRect::new(70, 428, 56, 28);
pub(super) const R_LBL_TSUN: BoxRect = BoxRect::new(162, 433, 36, 18);
pub(super) const R_TSUN: BoxRect = BoxRect::new(202, 428, 56, 28);
pub(super) const R_LBL_CHAT: BoxRect = BoxRect::new(294, 433, 36, 18);
pub(super) const R_CHAT: BoxRect = BoxRect::new(334, 428, 56, 28);
pub(super) const R_SEC_MEMORY: BoxRect = BoxRect::new(20, 472, 220, 18);
pub(super) const R_MEM_LIST: BoxRect = BoxRect::new(30, 500, 400, 66);
pub(super) const R_MEM_INPUT: BoxRect = BoxRect::new(30, 582, 230, 26);
pub(super) const R_MEM_ADD: BoxRect = BoxRect::new(268, 582, 68, 26);
pub(super) const R_MEM_DEL: BoxRect = BoxRect::new(344, 582, 86, 26);
pub(super) const R_MEM_COUNT: BoxRect = BoxRect::new(30, 614, 400, 18);
pub(super) const R_SEC_EGGS: BoxRect = BoxRect::new(20, 648, 260, 18);
pub(super) const R_VAL_EGGS: BoxRect = BoxRect::new(30, 676, 400, 72);
pub(super) const R_HINT: BoxRect = BoxRect::new(16, 778, 236, 20);
pub(super) const R_CANCEL: BoxRect = BoxRect::new(262, 774, 86, 28);
pub(super) const R_SAVE: BoxRect = BoxRect::new(358, 774, 86, 28);

pub(super) const INPUT_FRAMES: [(i32, BoxRect); 7] = [
    (ID_NAME_EDIT, R_NAME),
    (ID_AGE_EDIT, R_AGE),
    (ID_EDIT_CLING, R_CLING),
    (ID_EDIT_TSUN, R_TSUN),
    (ID_EDIT_CHAT, R_CHAT),
    (ID_MEM_LIST, R_MEM_LIST),
    (ID_MEM_INPUT, R_MEM_INPUT),
];

const LAYOUT_SPECS: [(i32, BoxRect); 37] = [
    (ID_SEC_BASE, BoxRect::new(20, 8, 200, 18)),
    (ID_LBL_NAME, BoxRect::new(30, 42, 68, 18)),
    (ID_NAME_EDIT, R_NAME.edit_inner()),
    (ID_LBL_BREED, BoxRect::new(30, 88, 68, 18)),
    (ID_BREED_COMBO, BoxRect::new(104, 84, 324, 220)),
    (ID_LBL_AGE, BoxRect::new(30, 134, 70, 18)),
    (ID_AGE_EDIT, R_AGE.edit_inner()),
    (ID_STAGE_LABEL, R_STAGE),
    (ID_SEC_GROWTH, BoxRect::new(20, 174, 200, 18)),
    (ID_LBL_TRAIT, BoxRect::new(30, 204, 72, 18)),
    (ID_VAL_TRAIT, BoxRect::new(106, 204, 322, 18)),
    (ID_LBL_MOOD, BoxRect::new(30, 238, 72, 18)),
    (ID_VAL_MOOD, BoxRect::new(106, 238, 322, 18)),
    (ID_LBL_DAYS, BoxRect::new(30, 272, 72, 18)),
    (ID_VAL_DAYS, BoxRect::new(106, 272, 322, 18)),
    (ID_VAL_DAYS_NOTE, BoxRect::new(106, 292, 322, 16)),
    (ID_LBL_TODAY, BoxRect::new(30, 322, 72, 18)),
    (ID_VAL_TODAY, BoxRect::new(106, 322, 322, 30)),
    (ID_LBL_BADGES, R_LBL_BADGES),
    (ID_VAL_BADGES, R_VAL_BADGES),
    (ID_SEC_PERSONALITY, R_SEC_PERSONALITY),
    (ID_LBL_CLING, R_LBL_CLING),
    (ID_EDIT_CLING, R_CLING.edit_inner()),
    (ID_LBL_TSUN, R_LBL_TSUN),
    (ID_EDIT_TSUN, R_TSUN.edit_inner()),
    (ID_LBL_CHAT, R_LBL_CHAT),
    (ID_EDIT_CHAT, R_CHAT.edit_inner()),
    (ID_SEC_MEMORY, R_SEC_MEMORY),
    (ID_MEM_LIST, R_MEM_LIST.list_inner()),
    (ID_MEM_INPUT, R_MEM_INPUT.edit_inner()),
    (ID_MEM_ADD, R_MEM_ADD),
    (ID_MEM_DEL, R_MEM_DEL),
    (ID_MEM_COUNT, R_MEM_COUNT),
    (ID_SEC_EGGS, R_SEC_EGGS),
    (ID_VAL_EGGS, R_VAL_EGGS),
    (ID_HINT_LABEL, R_HINT),
    (IDCANCEL.0, R_CANCEL),
];

#[derive(Clone, Copy)]
pub(super) struct FontHandles {
    pub(super) body: HFONT,
    pub(super) semibold: HFONT,
    pub(super) section: HFONT,
    pub(super) caption: HFONT,
}

pub(super) fn is_window_bg_static(id: i32) -> bool {
    matches!(
        id,
        ID_SEC_BASE
            | ID_SEC_GROWTH
            | ID_SEC_PERSONALITY
            | ID_SEC_MEMORY
            | ID_SEC_EGGS
            | ID_HINT_LABEL
    )
}

pub(super) fn is_secondary_static(id: i32) -> bool {
    matches!(
        id,
        ID_SEC_BASE
            | ID_SEC_GROWTH
            | ID_SEC_PERSONALITY
            | ID_SEC_MEMORY
            | ID_SEC_EGGS
            | ID_STAGE_LABEL
            | ID_VAL_DAYS_NOTE
            | ID_LBL_TRAIT
            | ID_LBL_MOOD
            | ID_LBL_DAYS
            | ID_LBL_TODAY
            | ID_LBL_BADGES
            | ID_LBL_CLING
            | ID_LBL_TSUN
            | ID_LBL_CHAT
            | ID_MEM_COUNT
    )
}

pub(super) fn format_memory_count(count: usize) -> String {
    if count == 0 {
        "还没有记下特别的事，可以输入一条点「记住」".to_string()
    } else {
        format!("共 {count} 条显式记忆，点击「保存」后落盘生效")
    }
}

pub(super) fn format_age_input(age_months: f32) -> String {
    let rounded = (age_months * 10.0).round() / 10.0;
    if (rounded.fract()).abs() < 0.05 {
        format!("{}", rounded.round() as i32)
    } else {
        format!("{rounded:.1}")
    }
}

pub(super) fn breed_index(breed: Breed) -> usize {
    BREEDS.iter().position(|b| *b == breed).unwrap_or(0)
}

/// 在模态弹窗内创建基本档案编辑区、只读成长卡片、显式记忆管理区与底部操作按钮。
pub(super) unsafe fn populate_controls(
    hwnd: HWND,
    inst: HINSTANCE,
    dpi: i32,
    fonts: FontHandles,
    view: &PetProfileView,
) {
    let make = |class, text: &str, style: u32, r: BoxRect, font: HFONT, id: i32| unsafe {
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
    let st_wrap = WS_CHILD.0 | WS_VISIBLE.0 | SS_NOPREFIX_VAL;
    let edit_style = WS_CHILD.0 | WS_VISIBLE.0 | WS_TABSTOP.0 | ES_AUTOHSCROLL as u32;
    let btn_style = WS_CHILD.0 | WS_VISIBLE.0 | WS_TABSTOP.0 | BS_OWNERDRAW as u32;
    let add_label =
        |text: &str, r: BoxRect, font: HFONT, id: i32| make("STATIC", text, st_line, r, font, id);

    add_label("基本档案", LAYOUT_SPECS[0].1, fonts.section, ID_SEC_BASE);
    add_label("名字", LAYOUT_SPECS[1].1, fonts.body, ID_LBL_NAME);
    let name_edit = make(
        "EDIT",
        &view.name,
        edit_style,
        R_NAME.edit_inner(),
        fonts.body,
        ID_NAME_EDIT,
    );
    unsafe {
        set_cue_banner(name_edit, "给猫咪起个名字");
        SendMessageW(
            name_edit,
            EM_SETLIMITTEXT,
            Some(WPARAM(24)),
            Some(LPARAM(0)),
        );
    }

    add_label("品种", LAYOUT_SPECS[3].1, fonts.body, ID_LBL_BREED);
    let combo = make(
        "COMBOBOX",
        "",
        WS_CHILD.0 | WS_VISIBLE.0 | WS_TABSTOP.0 | WS_VSCROLL.0 | CBS_DROPDOWNLIST as u32,
        LAYOUT_SPECS[4].1,
        fonts.body,
        ID_BREED_COMBO,
    );
    for b in BREEDS {
        let wide = to_wide(b.label());
        unsafe {
            SendMessageW(
                combo,
                CB_ADDSTRING,
                Some(WPARAM(0)),
                Some(LPARAM(wide.as_ptr() as isize)),
            );
        }
    }
    unsafe {
        SendMessageW(
            combo,
            CB_SETCURSEL,
            Some(WPARAM(breed_index(view.breed))),
            Some(LPARAM(0)),
        );
    }

    add_label("猫龄(月)", LAYOUT_SPECS[5].1, fonts.body, ID_LBL_AGE);
    let age_text = format_age_input(view.age_months);
    let age_edit = make(
        "EDIT",
        &age_text,
        edit_style,
        R_AGE.edit_inner(),
        fonts.body,
        ID_AGE_EDIT,
    );
    unsafe {
        set_cue_banner(age_edit, "2-360");
        SendMessageW(age_edit, EM_SETLIMITTEXT, Some(WPARAM(8)), Some(LPARAM(0)));
    }
    let stage_text = format_age_with_stage(view.age_months);
    add_label(&stage_text, R_STAGE, fonts.caption, ID_STAGE_LABEL);

    let trait_val = format!("{} · {}", view.personality_label, view.body_shape);
    let mood_val = format!(
        "{}（喜{}% / 惊{}% / 怒{}%）",
        view.mood_summary,
        (view.affect.joy.clamp(0.0, 1.0) * 100.0).round() as u32,
        (view.affect.fear.clamp(0.0, 1.0) * 100.0).round() as u32,
        (view.affect.anger.clamp(0.0, 1.0) * 100.0).round() as u32
    );
    let days_val = format!(
        "已相伴 {} 天 · {}",
        view.companion_days, view.intimacy_stage
    );
    for (text, idx, font, id) in [
        ("成长与陪伴", 8, fonts.section, ID_SEC_GROWTH),
        ("性格体型", 9, fonts.caption, ID_LBL_TRAIT),
        (trait_val.as_str(), 10, fonts.body, ID_VAL_TRAIT),
        ("当前心情", 11, fonts.caption, ID_LBL_MOOD),
        (mood_val.as_str(), 12, fonts.body, ID_VAL_MOOD),
        ("陪伴天数", 13, fonts.caption, ID_LBL_DAYS),
        (days_val.as_str(), 14, fonts.semibold, ID_VAL_DAYS),
        (
            view.intimacy_note.as_str(),
            15,
            fonts.caption,
            ID_VAL_DAYS_NOTE,
        ),
        ("今日记录", 16, fonts.caption, ID_LBL_TODAY),
    ] {
        add_label(text, LAYOUT_SPECS[idx].1, font, id);
    }
    let mut today_lines = Vec::new();
    if !view.today_summary.trim().is_empty() {
        today_lines.push(view.today_summary.as_str());
    }
    if !view.pedometer_summary.trim().is_empty() {
        today_lines.push(view.pedometer_summary.as_str());
    }
    if !view.focus_week_bar.trim().is_empty() {
        today_lines.push(view.focus_week_bar.as_str());
    }
    if !view.mood_week_bar.trim().is_empty() {
        today_lines.push(view.mood_week_bar.as_str());
    }
    let today_with_pedometer = today_lines.join("\n");
    make(
        "STATIC",
        &today_with_pedometer,
        st_wrap,
        LAYOUT_SPECS[17].1,
        fonts.body,
        ID_VAL_TODAY,
    );

    unsafe { super::personality::populate_personality_card(hwnd, inst, dpi, fonts, view) };
    unsafe { super::memory::populate_memory_card(hwnd, inst, dpi, fonts, view) };
    unsafe { super::eggs::populate_eggs_card(hwnd, inst, dpi, fonts, view) };
    add_label("", R_HINT, fonts.caption, ID_HINT_LABEL);

    let cancel_btn = make(
        "BUTTON", "取消", btn_style, R_CANCEL, fonts.body, IDCANCEL.0,
    );
    let save_btn = make("BUTTON", "保存", btn_style, R_SAVE, fonts.semibold, IDOK.0);
    unsafe {
        widgets::attach_widget(
            cancel_btn,
            WidgetKind::Push {
                kind: ButtonKind::Secondary,
                bg: SurfaceRole::Window,
            },
            false,
        );
        widgets::attach_widget(
            save_btn,
            WidgetKind::Push {
                kind: ButtonKind::Primary,
                bg: SurfaceRole::Window,
            },
            false,
        );
    }
}

/// DPI 变化时按逻辑表重排全部子控件位置与尺寸。
pub(super) unsafe fn apply_layout(hwnd: HWND, dpi: i32) {
    for &(id, r) in &LAYOUT_SPECS {
        if let Ok(child) = unsafe { GetDlgItem(Some(hwnd), id) } {
            unsafe { move_child(child, dpi, r.x, r.y, r.w, r.h) };
        }
    }
    if let Ok(save_btn) = unsafe { GetDlgItem(Some(hwnd), IDOK.0) } {
        unsafe { move_child(save_btn, dpi, R_SAVE.x, R_SAVE.y, R_SAVE.w, R_SAVE.h) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn overlaps(a: BoxRect, b: BoxRect) -> bool {
        a.x < b.x + b.w && a.x + a.w > b.x && a.y < b.y + b.h && a.y + a.h > b.y
    }

    #[test]
    fn profile_dialog_controls_do_not_overlap_and_stay_within_client() {
        let mut rects: Vec<(i32, BoxRect)> = LAYOUT_SPECS
            .iter()
            .map(|&(id, r)| {
                let closed = match id {
                    ID_BREED_COMBO => R_BREED,
                    ID_MEM_LIST => R_MEM_LIST,
                    ID_MEM_INPUT => R_MEM_INPUT,
                    ID_NAME_EDIT => R_NAME,
                    ID_AGE_EDIT => R_AGE,
                    ID_EDIT_CLING => R_CLING,
                    ID_EDIT_TSUN => R_TSUN,
                    ID_EDIT_CHAT => R_CHAT,
                    _ => r,
                };
                (id, closed)
            })
            .collect();
        rects.push((IDOK.0, R_SAVE));
        for &(id, r) in &rects {
            assert!(
                r.x >= 0 && r.y >= 0 && r.x + r.w <= CLIENT_W && r.y + r.h <= CLIENT_H,
                "控件 {id} 超出客户端边界：({},{},{},{})",
                r.x,
                r.y,
                r.w,
                r.h
            );
        }
        for i in 0..rects.len() {
            for j in (i + 1)..rects.len() {
                assert!(
                    !overlaps(rects[i].1, rects[j].1),
                    "控件 {} 与 {} 发生重叠",
                    rects[i].0,
                    rects[j].0
                );
            }
        }
    }
}
