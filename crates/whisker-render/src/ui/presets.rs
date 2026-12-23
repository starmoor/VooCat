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

/// 暖棕可可深色主题（软萌手账风格的深色配对：低饱和烘焙可可底、暖奶油文字与柔焦糖强调色）。
pub const WARM_COCOA: Theme = Theme {
    window_bg: [36, 30, 26, 255],
    sidebar_bg: [43, 36, 31, 255],
    card_bg: [48, 40, 35, 255],
    card_border: [244, 224, 200, 26],
    card_border_solid: [74, 62, 54, 255],
    divider: [244, 224, 200, 30],
    menu_bg: [44, 37, 32, 214],
    menu_border: [12, 8, 6, 152],
    menu_inner_rim: [244, 224, 200, 38],
    accent: [232, 148, 86, 255],
    accent_hover: [242, 164, 106, 255],
    accent_pressed: [208, 124, 66, 255],
    accent_disabled: [112, 78, 56, 255],
    destructive: [248, 118, 108, 255],
    destructive_bg_hover: [92, 46, 44, 255],
    destructive_bg_pressed: [112, 52, 48, 255],
    destructive_border: [248, 118, 108, 118],
    btn_bg: [64, 54, 47, 255],
    btn_hover: [76, 65, 57, 255],
    btn_pressed: [54, 45, 39, 255],
    btn_disabled: [52, 44, 38, 255],
    btn_border: [244, 224, 200, 28],
    btn_border_bottom: [12, 8, 6, 100],
    toggle_off: [84, 72, 64, 255],
    toggle_off_hover: [98, 84, 74, 255],
    toggle_off_disabled: [62, 53, 47, 255],
    toggle_knob: [248, 240, 230, 255],
    seg_track: [244, 224, 200, 22],
    seg_hover: [244, 224, 200, 18],
    seg_thumb: [88, 75, 66, 255],
    seg_thumb_pressed: [74, 63, 55, 255],
    seg_thumb_disabled: [66, 56, 49, 210],
    seg_sep: [244, 224, 200, 32],
    input_bg: [28, 23, 20, 255],
    input_disabled_bg: [38, 32, 28, 255],
    input_border: [82, 69, 60, 255],
    input_border_bottom: [18, 14, 12, 255],
    input_focus_ring: [232, 148, 86, 132],
    text_primary: [244, 236, 226, 255],
    text_secondary: [182, 166, 150, 255],
    text_disabled: [124, 112, 100, 255],
    text_on_accent: [34, 24, 18, 255],
    radius_card: 10.0,
    radius_menu: 10.0,
    radius_menu_item: 5.5,
    radius_control: 6.0,
    radius_input: 6.0,
    radius_checkbox: 4.0,
};

/// 晴空柔蓝浅色主题（柔蓝微光风格的浅色配对：清透冷调雾蓝底板、细腻青灰描边与晴蓝强调色）。
pub const FROST_BLUE: Theme = Theme {
    window_bg: [242, 247, 253, 255],
    sidebar_bg: [232, 240, 250, 255],
    card_bg: [250, 252, 255, 255],
    card_border: [38, 72, 122, 22],
    card_border_solid: [204, 218, 236, 255],
    divider: [38, 72, 122, 24],
    menu_bg: [244, 248, 254, 216],
    menu_border: [38, 72, 122, 40],
    menu_inner_rim: [255, 255, 255, 215],
    accent: [38, 114, 224, 255],
    accent_hover: [26, 98, 206, 255],
    accent_pressed: [18, 82, 182, 255],
    accent_disabled: [162, 194, 238, 255],
    destructive: [212, 52, 58, 255],
    destructive_bg_hover: [254, 240, 242, 255],
    destructive_bg_pressed: [252, 224, 228, 255],
    destructive_border: [212, 52, 58, 74],
    btn_bg: [252, 254, 255, 255],
    btn_hover: [238, 244, 252, 255],
    btn_pressed: [224, 234, 248, 255],
    btn_disabled: [236, 242, 250, 255],
    btn_border: [38, 72, 122, 32],
    btn_border_bottom: [38, 72, 122, 52],
    toggle_off: [190, 204, 222, 255],
    toggle_off_hover: [174, 190, 212, 255],
    toggle_off_disabled: [216, 226, 238, 255],
    toggle_knob: [255, 255, 255, 255],
    seg_track: [38, 72, 122, 22],
    seg_hover: [255, 255, 255, 130],
    seg_thumb: [255, 255, 255, 255],
    seg_thumb_pressed: [236, 244, 252, 255],
    seg_thumb_disabled: [242, 247, 253, 210],
    seg_sep: [38, 72, 122, 30],
    input_bg: [255, 255, 255, 255],
    input_disabled_bg: [236, 242, 250, 255],
    input_border: [194, 210, 230, 255],
    input_border_bottom: [170, 190, 214, 255],
    input_focus_ring: [38, 114, 224, 110],
    text_primary: [24, 34, 52, 255],
    text_secondary: [88, 106, 132, 255],
    text_disabled: [148, 164, 186, 255],
    text_on_accent: [255, 255, 255, 255],
    radius_card: 10.0,
    radius_menu: 10.0,
    radius_menu_item: 5.5,
    radius_control: 6.0,
    radius_input: 6.0,
    radius_checkbox: 4.0,
};

/// 外观明暗模式（与主题风格正交：任何主题风格都支持跟随系统、强制浅色或强制深色）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ColorMode {
    /// 跟随操作系统浅/深色设置。
    #[default]
    System,
    /// 强制浅色变体。
    Light,
    /// 强制深色变体。
    Dark,
}

impl ColorMode {
    pub const ALL: [Self; 3] = [Self::System, Self::Light, Self::Dark];

    pub const fn label(self) -> &'static str {
        match self {
            Self::System => "跟随系统",
            Self::Light => "浅色",
            Self::Dark => "深色",
        }
    }
}

/// 界面主题风格（每个风格均配备完整的浅色 + 深色配对与专属形态令牌）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ThemeStyle {
    /// 现代精致（Sequoia 浅/深 + 细条柱外文字）。
    #[default]
    Modern,
    /// 软萌手账（暖纸奶油浅 / 暖棕可可深 + 圆润胶囊柱内文字）。
    Cute,
    /// 柔蓝微光（晴空柔蓝浅 / 深夜柔蓝深 + 细条柱外文字）。
    Midnight,
}

impl ThemeStyle {
    pub const ALL: [Self; 3] = [Self::Modern, Self::Cute, Self::Midnight];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Modern => "现代精致",
            Self::Cute => "软萌手账",
            Self::Midnight => "柔蓝微光",
        }
    }
}

/// 正交组合后的全局外观规格（主题风格 × 明暗模式），向后兼容既有 5 个 `ui_theme` 键名。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct UiThemeSpec {
    pub style: ThemeStyle,
    pub mode: ColorMode,
}

impl UiThemeSpec {
    pub const fn new(style: ThemeStyle, mode: ColorMode) -> Self {
        Self { style, mode }
    }

    pub const fn from_preset(preset: UiThemePreset) -> Self {
        match preset {
            UiThemePreset::System => Self::new(ThemeStyle::Modern, ColorMode::System),
            UiThemePreset::Light => Self::new(ThemeStyle::Modern, ColorMode::Light),
            UiThemePreset::Dark => Self::new(ThemeStyle::Modern, ColorMode::Dark),
            UiThemePreset::WarmPaper => Self::new(ThemeStyle::Cute, ColorMode::Light),
            UiThemePreset::Midnight => Self::new(ThemeStyle::Midnight, ColorMode::Dark),
        }
    }

    pub const fn as_str(self) -> &'static str {
        match (self.style, self.mode) {
            (ThemeStyle::Modern, ColorMode::System) => "system",
            (ThemeStyle::Modern, ColorMode::Light) => "light",
            (ThemeStyle::Modern, ColorMode::Dark) => "dark",
            (ThemeStyle::Cute, ColorMode::System) => "cute-system",
            (ThemeStyle::Cute, ColorMode::Light) => "warm-paper",
            (ThemeStyle::Cute, ColorMode::Dark) => "cute-dark",
            (ThemeStyle::Midnight, ColorMode::System) => "midnight-system",
            (ThemeStyle::Midnight, ColorMode::Light) => "midnight-light",
            (ThemeStyle::Midnight, ColorMode::Dark) => "midnight",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim() {
            "system" => Some(Self::new(ThemeStyle::Modern, ColorMode::System)),
            "light" => Some(Self::new(ThemeStyle::Modern, ColorMode::Light)),
            "dark" => Some(Self::new(ThemeStyle::Modern, ColorMode::Dark)),
            "cute-system" => Some(Self::new(ThemeStyle::Cute, ColorMode::System)),
            "warm-paper" | "cute-light" => Some(Self::new(ThemeStyle::Cute, ColorMode::Light)),
            "cute-dark" => Some(Self::new(ThemeStyle::Cute, ColorMode::Dark)),
            "midnight-system" => Some(Self::new(ThemeStyle::Midnight, ColorMode::System)),
            "midnight-light" => Some(Self::new(ThemeStyle::Midnight, ColorMode::Light)),
            "midnight" | "midnight-dark" => Some(Self::new(ThemeStyle::Midnight, ColorMode::Dark)),
            _ => None,
        }
    }
}

/// 状态卡进度条形态风格（让主题不止改配色，还能驱动几何形态与文字排布）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MeterStyle {
    /// 现代精致：细长圆角条（4.5px），指标名与百分比在条上方左右对齐。
    SlimOutside,
    /// 软萌卡通：粗圆润胶囊水柱（22px），指标名与百分比直接嵌在胶囊内部左右对齐。
    PillInside,
}

/// 状态浮卡专属语义视觉令牌（按全局 `ThemeStyle` 与当前 `Theme` 派生，供未来扩展更多主题时统一接入）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StatusCardTokens {
    /// 进度条形态风格（细条柱外文字 vs 粗胶囊柱内文字）。
    pub meter_style: MeterStyle,
    /// Win11 DWM Acrylic 之上叠加的主题色晕（带 Alpha，保留实时背景模糊的同时体现主题色调）。
    pub acrylic_tint: [u8; 4],
    /// 进度条未填充轨道色。
    pub meter_track: [u8; 4],
    /// 进度条轨道轻描边（可选，卡通胶囊风用来勾勒柔和轮廓）。
    pub meter_border: Option<[u8; 4]>,
    /// 健康/良好语义色。
    pub meter_good: [u8; 4],
    /// 偏低/提醒语义色。
    pub meter_notice: [u8; 4],
    /// 告急/警示语义色。
    pub meter_warn: [u8; 4],
    /// 分区细分隔线色。
    pub divider: [u8; 4],
}

impl Theme {
    /// 按正交的 `UiThemeSpec`（风格 × 明暗）与系统深浅状态解析对应主题配色。
    pub const fn resolve_spec(spec: UiThemeSpec, system_dark: bool) -> &'static Self {
        let dark = match spec.mode {
            ColorMode::System => system_dark,
            ColorMode::Light => false,
            ColorMode::Dark => true,
        };
        match (spec.style, dark) {
            (ThemeStyle::Modern, false) => &super::SEQUOIA,
            (ThemeStyle::Modern, true) => &super::SEQUOIA_DARK,
            (ThemeStyle::Cute, false) => &WARM_PAPER,
            (ThemeStyle::Cute, true) => &WARM_COCOA,
            (ThemeStyle::Midnight, false) => &FROST_BLUE,
            (ThemeStyle::Midnight, true) => &MIDNIGHT,
        }
    }

    /// 按当前主题风格与明暗派生状态浮卡的语义配色与形态令牌。
    pub const fn status_card_tokens_for(&self, style: ThemeStyle) -> StatusCardTokens {
        match (style, self.is_dark()) {
            (ThemeStyle::Cute, false) => StatusCardTokens {
                meter_style: MeterStyle::PillInside,
                acrylic_tint: [250, 245, 236, 206],
                meter_track: [234, 224, 208, 255],
                meter_border: Some([92, 68, 42, 32]),
                meter_good: [176, 224, 184, 255],
                meter_notice: [248, 214, 148, 255],
                meter_warn: [246, 178, 170, 255],
                divider: [92, 68, 42, 42],
            },
            (ThemeStyle::Cute, true) => StatusCardTokens {
                meter_style: MeterStyle::PillInside,
                acrylic_tint: [36, 30, 26, 208],
                meter_track: [58, 49, 43, 255],
                meter_border: Some([244, 224, 200, 38]),
                meter_good: [74, 132, 92, 255],
                meter_notice: [164, 114, 52, 255],
                meter_warn: [168, 76, 70, 255],
                divider: [244, 224, 200, 40],
            },
            (ThemeStyle::Midnight, false) => StatusCardTokens {
                meter_style: MeterStyle::SlimOutside,
                acrylic_tint: [242, 247, 253, 198],
                meter_track: [38, 72, 122, 28],
                meter_border: None,
                meter_good: [42, 162, 108, 255],
                meter_notice: [216, 138, 32, 255],
                meter_warn: self.destructive,
                divider: [38, 72, 122, 36],
            },
            (ThemeStyle::Midnight, true) => StatusCardTokens {
                meter_style: MeterStyle::SlimOutside,
                acrylic_tint: [24, 29, 41, 198],
                meter_track: [196, 214, 245, 34],
                meter_border: None,
                meter_good: [82, 206, 148, 255],
                meter_notice: [246, 186, 78, 255],
                meter_warn: self.destructive,
                divider: [196, 214, 245, 44],
            },
            (ThemeStyle::Modern, false) => StatusCardTokens {
                meter_style: MeterStyle::SlimOutside,
                acrylic_tint: [250, 250, 252, 168],
                meter_track: [0, 0, 0, 24],
                meter_border: None,
                meter_good: [46, 168, 96, 255],
                meter_notice: [218, 140, 28, 255],
                meter_warn: self.destructive,
                divider: [0, 0, 0, 34],
            },
            (ThemeStyle::Modern, true) => StatusCardTokens {
                meter_style: MeterStyle::SlimOutside,
                acrylic_tint: [36, 36, 39, 168],
                meter_track: [255, 255, 255, 34],
                meter_border: None,
                meter_good: [74, 204, 128, 255],
                meter_notice: [245, 178, 66, 255],
                meter_warn: self.destructive,
                divider: [255, 255, 255, 42],
            },
        }
    }

    /// 兼容旧 `UiThemePreset` 入参的状态浮卡令牌派生。
    pub const fn status_card_tokens(&self, preset: UiThemePreset) -> StatusCardTokens {
        self.status_card_tokens_for(UiThemeSpec::from_preset(preset).style)
    }
}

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
