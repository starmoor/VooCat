//! Windows 专属 macOS 15 Sequoia 风格 UI 主题令牌与基础几何类型（仅 Windows 与单测编译，不随 macOS 产物链接）。
//! 子模块导航：基础几何与颜色缩放 `geometry`、基础图元与阴影 `primitives`、控件外观渲染 `controls`、弹出菜单排版与绘制 `menu`、主题预设与扩展配色 `presets`。
#![cfg(any(windows, test))]

pub mod controls;
mod geometry;
pub mod menu;
pub mod presets;
pub mod primitives;
#[cfg(test)]
mod tests;

pub use geometry::{CardSpec, DividerSpec, InputSpec, PanelSurface, UiRect, colorref, with_alpha};
pub(crate) use geometry::{hairline, rgba_color, safe_scale};
pub use presets::{
    ColorMode, FROST_BLUE, MIDNIGHT, MeterStyle, StatusCardTokens, ThemeStyle, UiThemePreset,
    UiThemeSpec, WARM_COCOA, WARM_PAPER,
};

/// macOS 15 Sequoia 视觉令牌（成熟克制的圆角、细描边与柔和投影，不做液态玻璃）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Theme {
    pub window_bg: [u8; 4],
    pub sidebar_bg: [u8; 4],
    pub card_bg: [u8; 4],
    pub card_border: [u8; 4],
    pub card_border_solid: [u8; 4],
    pub divider: [u8; 4],
    pub menu_bg: [u8; 4],
    pub menu_border: [u8; 4],
    pub menu_inner_rim: [u8; 4],
    pub accent: [u8; 4],
    pub accent_hover: [u8; 4],
    pub accent_pressed: [u8; 4],
    pub accent_disabled: [u8; 4],
    pub destructive: [u8; 4],
    pub destructive_bg_hover: [u8; 4],
    pub destructive_bg_pressed: [u8; 4],
    pub destructive_border: [u8; 4],
    pub btn_bg: [u8; 4],
    pub btn_hover: [u8; 4],
    pub btn_pressed: [u8; 4],
    pub btn_disabled: [u8; 4],
    pub btn_border: [u8; 4],
    pub btn_border_bottom: [u8; 4],
    pub toggle_off: [u8; 4],
    pub toggle_off_hover: [u8; 4],
    pub toggle_off_disabled: [u8; 4],
    pub toggle_knob: [u8; 4],
    pub seg_track: [u8; 4],
    pub seg_hover: [u8; 4],
    pub seg_thumb: [u8; 4],
    pub seg_thumb_pressed: [u8; 4],
    pub seg_thumb_disabled: [u8; 4],
    pub seg_sep: [u8; 4],
    pub input_bg: [u8; 4],
    pub input_disabled_bg: [u8; 4],
    pub input_border: [u8; 4],
    pub input_border_bottom: [u8; 4],
    pub input_focus_ring: [u8; 4],
    pub text_primary: [u8; 4],
    pub text_secondary: [u8; 4],
    pub text_disabled: [u8; 4],
    pub text_on_accent: [u8; 4],
    pub radius_card: f32,
    pub radius_menu: f32,
    pub radius_menu_item: f32,
    pub radius_control: f32,
    pub radius_input: f32,
    pub radius_checkbox: f32,
}

impl Theme {
    /// 按窗口底色亮度判断当前主题是否为深色，用于区分投影与高光强度。
    pub const fn is_dark(&self) -> bool {
        self.window_bg[0] < 128
    }

    /// 按深浅标志返回对应的内置 Sequoia 主题。
    pub const fn sequoia(dark: bool) -> &'static Self {
        if dark { &SEQUOIA_DARK } else { &SEQUOIA }
    }

    /// 按主题预设与系统深浅标志解析对应内置主题（`System` 严格恒等于 `Theme::sequoia(system_dark)`）。
    pub const fn resolve(preset: UiThemePreset, system_dark: bool) -> &'static Self {
        match preset {
            UiThemePreset::System => Self::sequoia(system_dark),
            UiThemePreset::Light => &SEQUOIA,
            UiThemePreset::Dark => &SEQUOIA_DARK,
            UiThemePreset::WarmPaper => &WARM_PAPER,
            UiThemePreset::Midnight => &MIDNIGHT,
        }
    }
}

/// 默认浅色主题（与 Windows 资源管理器一致的纯白窗底 + 轻柔浅灰导航栏/分组卡片 + 纯白浮起控件）。
pub const SEQUOIA: Theme = Theme {
    window_bg: [255, 255, 255, 255],
    sidebar_bg: [243, 243, 246, 255],
    card_bg: [247, 247, 249, 255],
    card_border: [0, 0, 0, 20],
    card_border_solid: [224, 224, 229, 255],
    divider: [0, 0, 0, 22],
    menu_bg: [248, 248, 250, 204],
    menu_border: [0, 0, 0, 38],
    menu_inner_rim: [255, 255, 255, 200],
    accent: [0, 122, 255, 255],
    accent_hover: [0, 108, 232, 255],
    accent_pressed: [0, 92, 204, 255],
    accent_disabled: [164, 202, 248, 255],
    destructive: [217, 45, 32, 255],
    destructive_bg_hover: [254, 242, 242, 255],
    destructive_bg_pressed: [253, 227, 226, 255],
    destructive_border: [217, 45, 32, 72],
    btn_bg: [255, 255, 255, 255],
    btn_hover: [248, 248, 250, 255],
    btn_pressed: [236, 236, 240, 255],
    btn_disabled: [245, 245, 247, 255],
    btn_border: [0, 0, 0, 32],
    btn_border_bottom: [0, 0, 0, 54],
    toggle_off: [204, 204, 210, 255],
    toggle_off_hover: [189, 189, 196, 255],
    toggle_off_disabled: [226, 226, 231, 255],
    toggle_knob: [255, 255, 255, 255],
    seg_track: [0, 0, 0, 22],
    seg_hover: [255, 255, 255, 110],
    seg_thumb: [255, 255, 255, 255],
    seg_thumb_pressed: [244, 244, 248, 255],
    seg_thumb_disabled: [248, 248, 250, 210],
    seg_sep: [0, 0, 0, 30],
    input_bg: [255, 255, 255, 255],
    input_disabled_bg: [244, 244, 247, 255],
    input_border: [206, 206, 212, 255],
    input_border_bottom: [184, 184, 192, 255],
    input_focus_ring: [0, 122, 255, 110],
    text_primary: [29, 29, 31, 255],
    text_secondary: [110, 110, 115, 255],
    text_disabled: [168, 168, 173, 255],
    text_on_accent: [255, 255, 255, 255],
    radius_card: 10.0,
    radius_menu: 10.0,
    radius_menu_item: 5.5,
    radius_control: 6.0,
    radius_input: 6.0,
    radius_checkbox: 4.0,
};

/// macOS 15 Sequoia 深色主题（低饱和炭灰层级、克制内高光细边与高对比度文字）。
pub const SEQUOIA_DARK: Theme = Theme {
    window_bg: [36, 36, 39, 255],
    sidebar_bg: [43, 43, 46, 255],
    card_bg: [46, 46, 50, 255],
    card_border: [255, 255, 255, 24],
    card_border_solid: [64, 64, 70, 255],
    divider: [255, 255, 255, 28],
    menu_bg: [44, 44, 48, 204],
    menu_border: [0, 0, 0, 148],
    menu_inner_rim: [255, 255, 255, 36],
    accent: [10, 132, 255, 255],
    accent_hover: [38, 148, 255, 255],
    accent_pressed: [0, 113, 227, 255],
    accent_disabled: [36, 78, 122, 255],
    destructive: [255, 105, 97, 255],
    destructive_bg_hover: [92, 42, 42, 255],
    destructive_bg_pressed: [112, 46, 46, 255],
    destructive_border: [255, 105, 97, 115],
    btn_bg: [66, 66, 72, 255],
    btn_hover: [78, 78, 85, 255],
    btn_pressed: [56, 56, 61, 255],
    btn_disabled: [54, 54, 58, 255],
    btn_border: [255, 255, 255, 26],
    btn_border_bottom: [0, 0, 0, 96],
    toggle_off: [82, 82, 88, 255],
    toggle_off_hover: [96, 96, 104, 255],
    toggle_off_disabled: [62, 62, 67, 255],
    toggle_knob: [245, 245, 247, 255],
    seg_track: [255, 255, 255, 20],
    seg_hover: [255, 255, 255, 18],
    seg_thumb: [92, 92, 99, 255],
    seg_thumb_pressed: [78, 78, 85, 255],
    seg_thumb_disabled: [70, 70, 76, 210],
    seg_sep: [255, 255, 255, 32],
    input_bg: [32, 32, 35, 255],
    input_disabled_bg: [40, 40, 44, 255],
    input_border: [74, 74, 80, 255],
    input_border_bottom: [20, 20, 22, 255],
    input_focus_ring: [10, 132, 255, 135],
    text_primary: [242, 242, 245, 255],
    text_secondary: [162, 162, 170, 255],
    text_disabled: [112, 112, 120, 255],
    text_on_accent: [255, 255, 255, 255],
    radius_card: 10.0,
    radius_menu: 10.0,
    radius_menu_item: 5.5,
    radius_control: 6.0,
    radius_input: 6.0,
    radius_checkbox: 4.0,
};
