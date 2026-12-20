//! 设置面板的 macOS 15 分组卡片布局、控件创建与 `WM_DPICHANGED` 重排表。
//! 子模块导航：子控件构建器 `builder`，DPI 重排表与布局测试 `layout`，分组卡片控件填充 `populate`。

use whisker_render::ui::{CardSpec, DividerSpec, InputSpec};
use windows::Win32::Graphics::Gdi::HFONT;

use super::*;

mod builder;
mod layout;
mod populate;
pub(super) use builder::Builder;
pub(in crate::settings_dialog) use layout::apply_layout;
pub(in crate::settings_dialog) use populate::populate_controls;
pub(super) use populate::{ACCESSORIES, AMBIENT_SOUNDS, BUBBLE_SKINS, WEATHER_KINDS};

pub(super) const CLIENT_W: i32 = 940;
pub(super) const CLIENT_H: i32 = 740;

pub(super) const SS_NOPREFIX_VAL: u32 = 0x0080;
pub(super) const SS_ENDELLIPSIS_VAL: u32 = 0x4000;
const ES_READONLY_VAL: u32 = 0x0800;

/// `DialogState` 中字体句柄的轻量借用快照，避免创建控件时持有 `RefCell` 借用。
#[derive(Clone, Copy)]
pub(super) struct FontHandles {
    pub(super) body: HFONT,
    pub(super) semibold: HFONT,
    pub(super) section: HFONT,
    pub(super) caption: HFONT,
}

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
        Self::new(self.x + 7, self.y + 4, self.w - 14, self.h - 8)
    }

    const fn list_inner(self) -> Self {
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

/// 三大分组卡片：1. 陪伴与行为（左上）、2. 外观、天气与声音（左下）、3. 对话、Mod 与高级（右栏）。
pub(super) const CARDS: [CardSpec; 3] = [
    CardSpec::new(16.0, 28.0, 536.0, 366.0),
    CardSpec::new(16.0, 418.0, 536.0, 262.0),
    CardSpec::new(568.0, 28.0, 356.0, 652.0),
];

const fn div(x0: f32, x1: f32, y: f32) -> DividerSpec {
    DividerSpec { x0, x1, y }
}

pub(super) const fn br(x: i32, y: i32, w: i32, h: i32) -> BoxRect {
    BoxRect::new(x, y, w, h)
}

pub(super) const DIVIDERS: [DividerSpec; 12] = [
    // Card 0: 陪伴与行为内部分隔线
    div(28.0, 540.0, 68.0),
    div(28.0, 540.0, 108.0),
    div(28.0, 540.0, 256.0),
    // Card 1: 外观、天气与声音内部分隔线
    div(28.0, 540.0, 464.0),
    div(28.0, 540.0, 506.0),
    div(28.0, 540.0, 548.0),
    div(28.0, 540.0, 590.0),
    div(28.0, 540.0, 632.0),
    // Card 2: 对话、Mod 与高级内部分隔线
    div(580.0, 912.0, 188.0),
    div(580.0, 912.0, 416.0),
    div(580.0, 912.0, 554.0),
    // 底部操作栏分隔线
    div(16.0, 924.0, 690.0),
];

pub(super) const R_POMO_FOCUS: BoxRect = br(100, 75, 48, 26);
pub(super) const R_POMO_BREAK: BoxRect = br(228, 75, 48, 26);
pub(super) const R_REM_PRUNE: BoxRect = br(446, 111, 94, 24);
pub(super) const R_REM_LIST: BoxRect = br(28, 140, 412, 48);
pub(super) const R_REM_DEL: BoxRect = br(448, 140, 92, 22);
pub(super) const R_REM_TOGGLE: BoxRect = br(448, 166, 92, 22);
pub(super) const R_REM_HINT: BoxRect = br(258, 197, 282, 18);
pub(super) const R_REM_TEXT: BoxRect = br(28, 222, 200, 26);
pub(super) const R_REM_EVERY: BoxRect = br(252, 222, 44, 26);
pub(super) const R_REM_WINDOW: BoxRect = br(320, 222, 120, 26);
pub(super) const R_REM_AT: BoxRect = br(234, 222, 206, 26);
pub(super) const R_REM_AT_DAILY: BoxRect = br(234, 222, 76, 26);
pub(super) const R_REM_DAYS: BoxRect = br(316, 222, 124, 26);
pub(super) const R_INST_LIST: BoxRect = br(28, 284, 412, 66);
pub(super) const R_CAT_NAME: BoxRect = br(68, 356, 372, 26);

pub(super) const R_WEATHER_CITY: BoxRect = br(362, 556, 178, 26);
pub(super) const R_VOLUME: BoxRect = br(88, 598, 48, 26);
pub(super) const R_AMBIENT_VOL: BoxRect = br(104, 640, 48, 26);

pub(super) const R_MODEL: BoxRect = br(626, 70, 194, 26);
pub(super) const R_MODEL_PICK: BoxRect = br(824, 70, 26, 26);
pub(super) const R_BASE_URL: BoxRect = br(638, 118, 274, 26);
pub(super) const R_KEY: BoxRect = br(638, 152, 274, 26);
pub(super) const R_MOD_LIST: BoxRect = br(580, 218, 332, 126);
pub(super) const R_DATA_DIR: BoxRect = br(640, 562, 146, 26);

pub(super) const INPUT_FRAMES: [(i32, BoxRect); 18] = [
    (ID_LLM_MODEL, R_MODEL),
    (ID_LLM_BASE_URL, R_BASE_URL),
    (ID_LLM_KEY, R_KEY),
    (ID_WEATHER_CITY, R_WEATHER_CITY),
    (ID_VOLUME, R_VOLUME),
    (ID_AMBIENT_VOL, R_AMBIENT_VOL),
    (ID_DATA_DIR, R_DATA_DIR),
    (ID_REM_LIST, R_REM_LIST),
    (ID_REM_TEXT, R_REM_TEXT),
    (ID_REM_EVERY, R_REM_EVERY),
    (ID_REM_WINDOW, R_REM_WINDOW),
    (ID_REM_AT, R_REM_AT),
    (ID_REM_DAYS, R_REM_DAYS),
    (ID_INST_LIST, R_INST_LIST),
    (ID_CAT_NAME, R_CAT_NAME),
    (ID_MOD_LIST, R_MOD_LIST),
    (ID_POMO_FOCUS, R_POMO_FOCUS),
    (ID_POMO_BREAK, R_POMO_BREAK),
];

/// 根据当前提醒模式返回 `ID_REM_AT` 的逻辑外框（每天模式让位给 `ID_REM_DAYS`）。
pub(super) const fn rem_at_frame(rem_mode: usize) -> BoxRect {
    if rem_mode == 1 {
        R_REM_AT_DAILY
    } else {
        R_REM_AT
    }
}

/// 返回给定输入框在当前提醒模式下的逻辑外框。
pub(super) const fn input_frame_for_mode(id: i32, default: BoxRect, rem_mode: usize) -> BoxRect {
    if id == ID_REM_AT {
        rem_at_frame(rem_mode)
    } else {
        default
    }
}

pub(super) fn visible_input_frame(id: i32, rem_mode: usize) -> bool {
    match id {
        ID_REM_AT => rem_mode != 0,
        ID_REM_DAYS => rem_mode == 1,
        ID_REM_EVERY | ID_REM_WINDOW => rem_mode == 0,
        _ => true,
    }
}
