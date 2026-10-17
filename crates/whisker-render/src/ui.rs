//! 共享 macOS 15 Sequoia 风格 UI 主题令牌与基础几何类型（纯计算，供 Windows 与后续 macOS 平台层共用）。
//! 子模块导航：基础图元与阴影 `primitives`、控件外观渲染 `controls`、弹出菜单排版与绘制 `menu`。

use tiny_skia::Color;

pub mod controls;
pub mod menu;
pub mod primitives;
#[cfg(test)]
mod tests;

/// macOS 15 Sequoia 浅色视觉令牌（成熟克制的圆角、细描边与柔和投影，不做液态玻璃）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Theme {
    pub window_bg: [u8; 4],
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
    pub toggle_knob: [u8; 4],
    pub seg_track: [u8; 4],
    pub seg_thumb: [u8; 4],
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

/// 默认 macOS 15 Sequoia 浅色主题。
pub const SEQUOIA: Theme = Theme {
    window_bg: [245, 245, 247, 255],
    card_bg: [255, 255, 255, 255],
    card_border: [0, 0, 0, 22],
    card_border_solid: [224, 224, 229, 255],
    divider: [0, 0, 0, 18],
    menu_bg: [248, 248, 250, 247],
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
    btn_hover: [244, 244, 247, 255],
    btn_pressed: [232, 232, 237, 255],
    btn_disabled: [247, 247, 249, 255],
    btn_border: [0, 0, 0, 34],
    btn_border_bottom: [0, 0, 0, 58],
    toggle_off: [204, 204, 210, 255],
    toggle_off_hover: [189, 189, 196, 255],
    toggle_knob: [255, 255, 255, 255],
    seg_track: [0, 0, 0, 18],
    seg_thumb: [255, 255, 255, 255],
    seg_sep: [0, 0, 0, 30],
    input_bg: [255, 255, 255, 255],
    input_disabled_bg: [242, 242, 246, 255],
    input_border: [208, 208, 214, 255],
    input_border_bottom: [186, 186, 194, 255],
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

/// 逻辑像素矩形。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UiRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl UiRect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub const fn right(self) -> f32 {
        self.x + self.w
    }

    pub const fn bottom(self) -> f32 {
        self.y + self.h
    }

    pub fn contains(self, px: f32, py: f32) -> bool {
        px >= self.x && px < self.right() && py >= self.y && py < self.bottom()
    }
}

/// 分组内嵌卡片描述。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CardSpec {
    pub rect: UiRect,
    pub radius: f32,
}

impl CardSpec {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self {
            rect: UiRect::new(x, y, w, h),
            radius: SEQUOIA.radius_card,
        }
    }
}

/// 卡片内或底栏水平细分隔线。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DividerSpec {
    pub x0: f32,
    pub x1: f32,
    pub y: f32,
}

/// 原生输入框/列表外围的圆角描边框描述。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InputSpec {
    pub rect: UiRect,
    pub focused: bool,
    pub enabled: bool,
}

impl InputSpec {
    pub const fn new(x: f32, y: f32, w: f32, h: f32, focused: bool, enabled: bool) -> Self {
        Self {
            rect: UiRect::new(x, y, w, h),
            focused,
            enabled,
        }
    }
}

/// 面板背景自绘所需的卡片、分隔线与输入框描边集合。
#[derive(Debug, Clone, Copy)]
pub struct PanelSurface<'a> {
    pub bg: [u8; 4],
    pub cards: &'a [CardSpec],
    pub dividers: &'a [DividerSpec],
    pub inputs: &'a [InputSpec],
}

/// 将 RGBA 颜色转为 Win32 `COLORREF` (`0x00BBGGRR`)。
pub const fn colorref(rgba: [u8; 4]) -> u32 {
    (rgba[0] as u32) | ((rgba[1] as u32) << 8) | ((rgba[2] as u32) << 16)
}

pub(crate) fn rgba_color(rgba: [u8; 4]) -> Color {
    Color::from_rgba8(rgba[0], rgba[1], rgba[2], rgba[3])
}

/// 把逻辑缩放钳制为正有限值，与 `Canvas` 内部一致。
pub(crate) fn safe_scale(scale: f32) -> f32 {
    if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    }
}

/// 按当前缩放计算 1 个设备像素对应的逻辑宽度（至少 0.5，避免超细发虚）。
pub(crate) fn hairline(scale: f32) -> f32 {
    (1.0 / safe_scale(scale)).clamp(0.5, 1.0)
}
