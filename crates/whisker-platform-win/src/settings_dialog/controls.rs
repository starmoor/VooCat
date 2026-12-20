//! 设置面板的 macOS 15 Sequoia 侧边栏 + 单列分组卡片几何、6 分页卡片表与输入框外框定义。
//! 子模块导航：子控件构建器 `builder`，DPI 重排、分页显隐与布局测试 `layout`，6 分页控件填充 `populate`。

use whisker_render::ui::{CardSpec, DividerSpec, InputSpec};
use windows::Win32::Graphics::Gdi::HFONT;

use super::*;

mod builder;
mod layout;
mod populate;
pub(super) use builder::Builder;
pub(in crate::settings_dialog) use layout::{apply_layout, sync_page_visibility};
pub(in crate::settings_dialog) use populate::populate_controls;
pub(super) use populate::{ACCESSORIES, AMBIENT_SOUNDS, BUBBLE_SKINS, WEATHER_KINDS};

pub(super) const CLIENT_W: i32 = 780;
pub(super) const CLIENT_H: i32 = 640;

pub(super) const PAGE_COMPANION: usize = 0;
pub(super) const PAGE_REMINDERS: usize = 1;
pub(super) const PAGE_APPEARANCE: usize = 2;
pub(super) const PAGE_AUDIO: usize = 3;
pub(super) const PAGE_LLM_MODS: usize = 4;
pub(super) const PAGE_ADVANCED: usize = 5;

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

const fn div(x0: f32, x1: f32, y: f32) -> DividerSpec {
    DividerSpec { x0, x1, y }
}

pub(super) const fn br(x: i32, y: i32, w: i32, h: i32) -> BoxRect {
    BoxRect::new(x, y, w, h)
}

/// 右侧卡片统一水平范围 `x = 196..760`（宽 `564px`，左右各留 `20px` 呼吸边距）。
const CARDS_COMPANION: [CardSpec; 2] = [
    CardSpec::new(196.0, 46.0, 564.0, 152.0),
    CardSpec::new(196.0, 214.0, 564.0, 168.0),
];
const CARDS_REMINDERS: [CardSpec; 2] = [
    CardSpec::new(196.0, 46.0, 564.0, 208.0),
    CardSpec::new(196.0, 268.0, 564.0, 306.0),
];
const CARDS_APPEARANCE: [CardSpec; 2] = [
    CardSpec::new(196.0, 46.0, 564.0, 164.0),
    CardSpec::new(196.0, 226.0, 564.0, 126.0),
];
const CARDS_AUDIO: [CardSpec; 2] = [
    CardSpec::new(196.0, 46.0, 564.0, 84.0),
    CardSpec::new(196.0, 146.0, 564.0, 126.0),
];
const CARDS_LLM_MODS: [CardSpec; 3] = [
    CardSpec::new(196.0, 46.0, 564.0, 204.0),
    CardSpec::new(196.0, 262.0, 564.0, 172.0),
    CardSpec::new(196.0, 446.0, 564.0, 128.0),
];
const CARDS_ADVANCED: [CardSpec; 2] = [
    CardSpec::new(196.0, 46.0, 564.0, 96.0),
    CardSpec::new(196.0, 158.0, 564.0, 46.0),
];

/// 按分页索引返回该页右侧全部单列分组卡片。
pub(super) const fn page_cards(page: usize) -> &'static [CardSpec] {
    match page {
        PAGE_REMINDERS => &CARDS_REMINDERS,
        PAGE_APPEARANCE => &CARDS_APPEARANCE,
        PAGE_AUDIO => &CARDS_AUDIO,
        PAGE_LLM_MODS => &CARDS_LLM_MODS,
        PAGE_ADVANCED => &CARDS_ADVANCED,
        _ => &CARDS_COMPANION,
    }
}

const DIVS_COMPANION: [DividerSpec; 4] = [
    div(212.0, 744.0, 84.0),
    div(212.0, 744.0, 122.0),
    div(212.0, 744.0, 160.0),
    div(176.0, 780.0, 588.0),
];
const DIVS_REMINDERS: [DividerSpec; 3] = [
    div(212.0, 744.0, 82.0),
    div(212.0, 744.0, 162.0),
    div(176.0, 780.0, 588.0),
];
const DIVS_APPEARANCE: [DividerSpec; 6] = [
    div(212.0, 744.0, 87.0),
    div(212.0, 744.0, 128.0),
    div(212.0, 744.0, 169.0),
    div(212.0, 744.0, 268.0),
    div(212.0, 744.0, 310.0),
    div(176.0, 780.0, 588.0),
];
const DIVS_AUDIO: [DividerSpec; 4] = [
    div(212.0, 744.0, 88.0),
    div(212.0, 744.0, 188.0),
    div(212.0, 744.0, 230.0),
    div(176.0, 780.0, 588.0),
];
const DIVS_LLM_MODS: [DividerSpec; 5] = [
    div(212.0, 744.0, 84.0),
    div(212.0, 744.0, 122.0),
    div(212.0, 744.0, 172.0),
    div(212.0, 744.0, 210.0),
    div(176.0, 780.0, 588.0),
];
const DIVS_ADVANCED: [DividerSpec; 1] = [div(176.0, 780.0, 588.0)];

/// 按分页索引返回该页卡片内行分隔线与固定底栏顶部分隔线。
pub(super) const fn page_dividers(page: usize) -> &'static [DividerSpec] {
    match page {
        PAGE_REMINDERS => &DIVS_REMINDERS,
        PAGE_APPEARANCE => &DIVS_APPEARANCE,
        PAGE_AUDIO => &DIVS_AUDIO,
        PAGE_LLM_MODS => &DIVS_LLM_MODS,
        PAGE_ADVANCED => &DIVS_ADVANCED,
        _ => &DIVS_COMPANION,
    }
}

// Page 0: 陪伴与行为
pub(super) const R_POMO_FOCUS: BoxRect = br(520, 166, 48, 26);
pub(super) const R_POMO_BREAK: BoxRect = br(648, 166, 48, 26);
pub(super) const R_INST_LIST: BoxRect = br(212, 254, 428, 58);
pub(super) const R_CAT_NAME: BoxRect = br(260, 324, 380, 26);

// Page 1: 定时提醒（独立日程风格分页）
pub(super) const R_REM_HINT: BoxRect = br(308, 58, 436, 18);
pub(super) const R_REM_TEXT: BoxRect = br(288, 90, 456, 26);
pub(super) const R_REM_EVERY: BoxRect = br(288, 172, 64, 26);
pub(super) const R_REM_AT: BoxRect = br(288, 172, 112, 26);
pub(super) const R_REM_WINDOW: BoxRect = br(288, 212, 156, 26);
pub(super) const R_REM_DAYS: BoxRect = br(288, 212, 156, 26);
pub(super) const R_REM_TOGGLE: BoxRect = br(456, 280, 92, 26);
pub(super) const R_REM_DEL: BoxRect = br(556, 280, 76, 26);
pub(super) const R_REM_PRUNE: BoxRect = br(640, 280, 104, 26);
pub(super) const R_REM_LIST: BoxRect = br(212, 316, 532, 242);

// Page 2: 外观与天气
pub(super) const R_WEATHER_CITY: BoxRect = br(528, 318, 216, 26);

// Page 3: 声音与白噪音
pub(super) const R_VOLUME: BoxRect = br(680, 54, 64, 26);
pub(super) const R_AMBIENT_VOL: BoxRect = br(680, 196, 64, 26);

// Page 4: 对话与 Mod
pub(super) const R_MODEL: BoxRect = br(292, 128, 352, 26);
pub(super) const R_MODEL_PICK: BoxRect = br(650, 128, 26, 26);
pub(super) const R_BASE_URL: BoxRect = br(292, 178, 452, 26);
pub(super) const R_KEY: BoxRect = br(292, 216, 452, 26);
pub(super) const R_MOD_LIST: BoxRect = br(212, 304, 532, 90);

// Page 5: 高级与数据
pub(super) const R_DATA_DIR: BoxRect = br(292, 56, 304, 26);

pub(super) const INPUT_FRAMES: [(i32, BoxRect, usize); 18] = [
    (ID_POMO_FOCUS, R_POMO_FOCUS, PAGE_COMPANION),
    (ID_POMO_BREAK, R_POMO_BREAK, PAGE_COMPANION),
    (ID_INST_LIST, R_INST_LIST, PAGE_COMPANION),
    (ID_CAT_NAME, R_CAT_NAME, PAGE_COMPANION),
    (ID_REM_LIST, R_REM_LIST, PAGE_REMINDERS),
    (ID_REM_TEXT, R_REM_TEXT, PAGE_REMINDERS),
    (ID_REM_EVERY, R_REM_EVERY, PAGE_REMINDERS),
    (ID_REM_WINDOW, R_REM_WINDOW, PAGE_REMINDERS),
    (ID_REM_AT, R_REM_AT, PAGE_REMINDERS),
    (ID_REM_DAYS, R_REM_DAYS, PAGE_REMINDERS),
    (ID_WEATHER_CITY, R_WEATHER_CITY, PAGE_APPEARANCE),
    (ID_VOLUME, R_VOLUME, PAGE_AUDIO),
    (ID_AMBIENT_VOL, R_AMBIENT_VOL, PAGE_AUDIO),
    (ID_LLM_MODEL, R_MODEL, PAGE_LLM_MODS),
    (ID_LLM_BASE_URL, R_BASE_URL, PAGE_LLM_MODS),
    (ID_LLM_KEY, R_KEY, PAGE_LLM_MODS),
    (ID_MOD_LIST, R_MOD_LIST, PAGE_LLM_MODS),
    (ID_DATA_DIR, R_DATA_DIR, PAGE_ADVANCED),
];

/// 返回 `ID_REM_AT` 的逻辑外框（独立分页中「重复日期」独占下一行，无需挤压时间框宽度）。
pub(super) const fn rem_at_frame(_rem_mode: usize) -> BoxRect {
    R_REM_AT
}

/// 返回给定输入框在当前提醒模式下的逻辑外框。
pub(super) const fn input_frame_for_mode(id: i32, default: BoxRect, rem_mode: usize) -> BoxRect {
    if id == ID_REM_AT {
        rem_at_frame(rem_mode)
    } else {
        default
    }
}

pub(super) fn visible_input_frame(
    id: i32,
    owner_page: usize,
    active_page: usize,
    rem_mode: usize,
) -> bool {
    if owner_page != active_page {
        return false;
    }
    match id {
        ID_REM_AT => rem_mode != 0,
        ID_REM_DAYS => rem_mode == 1,
        ID_REM_EVERY | ID_REM_WINDOW => rem_mode == 0,
        _ => true,
    }
}
