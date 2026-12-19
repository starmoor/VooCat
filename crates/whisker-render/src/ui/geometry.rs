//! Sequoia UI 基础几何描述类型、颜色转换与像素缩放辅助。

use tiny_skia::Color;

use super::SEQUOIA;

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

/// 替换 RGBA 颜色的 alpha 通道。
pub const fn with_alpha(rgba: [u8; 4], alpha: u8) -> [u8; 4] {
    [rgba[0], rgba[1], rgba[2], alpha]
}

pub(crate) fn rgba_color(rgba: [u8; 4]) -> Color {
    Color::from_rgba8(rgba[0], rgba[1], rgba[2], rgba[3])
}

/// 把逻辑缩放钳制到 `0.25..=16.0` 的正有限值，与 `whisker_core::geom::safe_scale` 对齐。
pub(crate) fn safe_scale(scale: f32) -> f32 {
    if scale.is_finite() && scale > 0.0 {
        scale.clamp(0.25, 16.0)
    } else {
        1.0
    }
}

/// 按当前缩放计算 1 个设备像素对应的逻辑宽度（至少 0.5，避免超细发虚）。
pub(crate) fn hairline(scale: f32) -> f32 {
    (1.0 / safe_scale(scale)).clamp(0.5, 1.0)
}
