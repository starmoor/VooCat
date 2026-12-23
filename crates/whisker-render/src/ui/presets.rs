//! 全局 UI 主题预设枚举与内置扩展配色表（跟随系统、纯净浅色、炭灰深色、暖纸奶油、深夜柔蓝）。

use super::Theme;

/// 全局 UI 主题预设枚举（默认 `System`，严格兼容既有 Sequoia 深浅外观）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum UiThemePreset {
    /// 跟随系统深浅色设置。
    #[default]
    System,
    /// 纯净浅色（Sequoia 浅色）。
    Light,
    /// 炭灰深色（Sequoia 深色）。
    Dark,
    /// 暖纸奶油浅色主题。
    WarmPaper,
    /// 深夜柔蓝深色主题。
    Midnight,
}

impl UiThemePreset {
    /// 全部五种内置主题预设（按 UI 展示顺序排列）。
    pub const ALL: [Self; 5] = [
        Self::System,
        Self::Light,
        Self::Dark,
        Self::WarmPaper,
        Self::Midnight,
    ];

    /// 持久化与 IPC 使用的规范化键名。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Light => "light",
            Self::Dark => "dark",
            Self::WarmPaper => "warm-paper",
            Self::Midnight => "midnight",
        }
    }

    /// 严格解析规范化主题预设键名（去首尾空白，未知值返回 `None`）。
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim() {
            "system" => Some(Self::System),
            "light" => Some(Self::Light),
            "dark" => Some(Self::Dark),
            "warm-paper" => Some(Self::WarmPaper),
            "midnight" => Some(Self::Midnight),
            _ => None,
        }
    }

    /// 供设置面板与菜单展示的简体中文名称。
    pub const fn label(self) -> &'static str {
        match self {
            Self::System => "跟随系统",
            Self::Light => "纯净浅色",
            Self::Dark => "炭灰深色",
            Self::WarmPaper => "暖纸奶油",
            Self::Midnight => "深夜柔蓝",
        }
    }
}

/// 暖纸奶油浅色主题：温和米白纸面、细腻暖棕描边与克制焦糖强调色。
pub const WARM_PAPER: Theme = Theme {
    window_bg: [250, 245, 236, 255],
    sidebar_bg: [242, 235, 222, 255],
    card_bg: [254, 251, 245, 255],
    card_border: [92, 68, 42, 24],
    card_border_solid: [224, 212, 194, 255],
    divider: [92, 68, 42, 26],
    menu_bg: [252, 248, 240, 216],
    menu_border: [92, 68, 42, 42],
    menu_inner_rim: [255, 252, 245, 210],
    accent: [194, 106, 46, 255],
    accent_hover: [176, 92, 36, 255],
    accent_pressed: [152, 76, 28, 255],
    accent_disabled: [226, 186, 156, 255],
    destructive: [196, 52, 40, 255],
    destructive_bg_hover: [252, 236, 232, 255],
    destructive_bg_pressed: [246, 220, 214, 255],
    destructive_border: [196, 52, 40, 78],
    btn_bg: [255, 252, 246, 255],
    btn_hover: [246, 239, 228, 255],
    btn_pressed: [236, 226, 210, 255],
    btn_disabled: [244, 238, 228, 255],
    btn_border: [92, 68, 42, 36],
    btn_border_bottom: [92, 68, 42, 58],
    toggle_off: [208, 196, 178, 255],
    toggle_off_hover: [194, 180, 160, 255],
    toggle_off_disabled: [228, 220, 206, 255],
    toggle_knob: [255, 252, 246, 255],
    seg_track: [92, 68, 42, 24],
    seg_hover: [255, 252, 246, 128],
    seg_thumb: [255, 252, 246, 255],
    seg_thumb_pressed: [244, 236, 224, 255],
    seg_thumb_disabled: [248, 242, 232, 210],
    seg_sep: [92, 68, 42, 32],
    input_bg: [255, 253, 249, 255],
    input_disabled_bg: [242, 236, 226, 255],
    input_border: [212, 198, 178, 255],
    input_border_bottom: [190, 174, 152, 255],
    input_focus_ring: [194, 106, 46, 105],
    text_primary: [48, 37, 29, 255],
    text_secondary: [116, 98, 82, 255],
    text_disabled: [172, 158, 142, 255],
    text_on_accent: [255, 252, 248, 255],
    radius_card: 10.0,
    radius_menu: 10.0,
    radius_menu_item: 5.5,
    radius_control: 6.0,
    radius_input: 6.0,
    radius_checkbox: 4.0,
};

/// 深夜柔蓝深色主题：低亮度海军蓝底色、柔和冷灰描边与清晰月光文字层级。
pub const MIDNIGHT: Theme = Theme {
    window_bg: [24, 29, 41, 255],
    sidebar_bg: [29, 35, 49, 255],
    card_bg: [34, 41, 56, 255],
    card_border: [196, 214, 245, 28],
    card_border_solid: [54, 65, 88, 255],
    divider: [196, 214, 245, 30],
    menu_bg: [30, 36, 51, 214],
    menu_border: [8, 12, 20, 158],
    menu_inner_rim: [196, 214, 245, 42],
    accent: [92, 156, 255, 255],
    accent_hover: [116, 172, 255, 255],
    accent_pressed: [68, 134, 236, 255],
    accent_disabled: [44, 68, 108, 255],
    destructive: [255, 118, 112, 255],
    destructive_bg_hover: [84, 40, 52, 255],
    destructive_bg_pressed: [104, 46, 58, 255],
    destructive_border: [255, 118, 112, 120],
    btn_bg: [48, 57, 78, 255],
    btn_hover: [58, 69, 94, 255],
    btn_pressed: [40, 48, 66, 255],
    btn_disabled: [40, 47, 63, 255],
    btn_border: [196, 214, 245, 30],
    btn_border_bottom: [8, 12, 20, 104],
    toggle_off: [64, 76, 102, 255],
    toggle_off_hover: [78, 92, 122, 255],
    toggle_off_disabled: [48, 56, 76, 255],
    toggle_knob: [236, 241, 250, 255],
    seg_track: [196, 214, 245, 22],
    seg_hover: [196, 214, 245, 20],
    seg_thumb: [72, 85, 114, 255],
    seg_thumb_pressed: [60, 72, 98, 255],
    seg_thumb_disabled: [54, 64, 86, 210],
    seg_sep: [196, 214, 245, 34],
    input_bg: [20, 24, 34, 255],
    input_disabled_bg: [28, 34, 46, 255],
    input_border: [62, 74, 100, 255],
    input_border_bottom: [12, 16, 24, 255],
    input_focus_ring: [92, 156, 255, 140],
    text_primary: [234, 239, 248, 255],
    text_secondary: [158, 171, 196, 255],
    text_disabled: [104, 116, 138, 255],
    text_on_accent: [255, 255, 255, 255],
    radius_card: 10.0,
    radius_menu: 10.0,
    radius_menu_item: 5.5,
    radius_control: 6.0,
    radius_input: 6.0,
    radius_checkbox: 4.0,
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::{SEQUOIA, SEQUOIA_DARK};

    fn relative_luminance(rgb: [u8; 4]) -> f64 {
        let ch = |v: u8| {
            let s = v as f64 / 255.0;
            if s <= 0.03928 {
                s / 12.92
            } else {
                ((s + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * ch(rgb[0]) + 0.7152 * ch(rgb[1]) + 0.0722 * ch(rgb[2])
    }

    fn contrast_ratio(a: [u8; 4], b: [u8; 4]) -> f64 {
        let la = relative_luminance(a);
        let lb = relative_luminance(b);
        let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
        (hi + 0.05) / (lo + 0.05)
    }

    #[test]
    fn presets_round_trip_and_reject_unknown() {
        assert_eq!(UiThemePreset::default(), UiThemePreset::System);
        assert_eq!(UiThemePreset::ALL.len(), 5);
        for preset in UiThemePreset::ALL {
            assert_eq!(UiThemePreset::parse(preset.as_str()), Some(preset));
            let padded = format!("  {}  ", preset.as_str());
            assert_eq!(UiThemePreset::parse(&padded), Some(preset));
            assert!(!preset.label().is_empty());
        }
        assert_eq!(UiThemePreset::parse(""), None);
        assert_eq!(UiThemePreset::parse("neon"), None);
        assert_eq!(UiThemePreset::parse("SYSTEM"), None);
    }

    #[test]
    fn resolve_system_matches_sequoia_and_contrast_is_readable() {
        assert_eq!(Theme::resolve(UiThemePreset::System, false), &SEQUOIA);
        assert_eq!(Theme::resolve(UiThemePreset::System, true), &SEQUOIA_DARK);
        assert_eq!(Theme::resolve(UiThemePreset::Light, true), &SEQUOIA);
        assert_eq!(Theme::resolve(UiThemePreset::Dark, false), &SEQUOIA_DARK);
        assert_eq!(Theme::resolve(UiThemePreset::WarmPaper, true), &WARM_PAPER);
        assert_eq!(Theme::resolve(UiThemePreset::Midnight, false), &MIDNIGHT);

        assert!(!SEQUOIA.is_dark());
        assert!(!WARM_PAPER.is_dark());
        assert!(SEQUOIA_DARK.is_dark());
        assert!(MIDNIGHT.is_dark());

        for preset in UiThemePreset::ALL {
            for sys_dark in [false, true] {
                let theme = Theme::resolve(preset, sys_dark);
                let ratio_card = contrast_ratio(theme.text_primary, theme.card_bg);
                let ratio_win = contrast_ratio(theme.text_primary, theme.window_bg);
                assert!(
                    ratio_card >= 4.5,
                    "{preset:?} (sys_dark={sys_dark}) card 对比度过低: {ratio_card:.2}"
                );
                assert!(
                    ratio_win >= 4.5,
                    "{preset:?} (sys_dark={sys_dark}) window 对比度过低: {ratio_win:.2}"
                );
            }
        }
    }
}
