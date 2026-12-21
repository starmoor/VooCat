//! 默认猫的逻辑画布常量、基础配色结构体 `Look` 与颜色辅助函数。

use tiny_skia::Color;

use super::{AccessoryKind, AccessorySet, CoatPattern};

/// 逻辑画布边长。
pub const CANVAS: u32 = 192;
/// 描边线宽，逻辑像素。
pub(crate) const LINE: f32 = 2.8;
/// 瞳孔恒为纯黑，不随虹膜配色变成金黄或其他浅色。
pub(crate) const PUPIL_RGBA: [u8; 4] = [0x16, 0x12, 0x12, 255];

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    pub fur: Color,
    pub stripe: Color,
    /// 远侧两条腿的毛色，比主体深一档。
    pub far: Color,
    pub cream: Color,
    pub outline: Color,
    pub pink: Color,
    /// 虹膜颜色（围绕纯黑瞳孔的一圈色环）。
    pub eye: Color,
    pub blush: Color,
    /// 品种毛色花纹模式（默认 `CoatPattern::Tabby`）。
    pub pattern: CoatPattern,
    /// 三花等双斑块品种的第二主斑色。
    pub patch: Color,
    /// 多槽位小配饰 / 季节头饰集合（默认 `AccessorySet::EMPTY`）。
    pub accessories: AccessorySet,
}

impl Default for Look {
    fn default() -> Self {
        Self::orange()
    }
}

impl Look {
    /// 橘猫：暖橘毛色配琥珀色虹膜与纯黑瞳孔。
    pub fn orange() -> Look {
        Look {
            fur: rgb(0xF7_B0_55),
            stripe: rgb(0xDC_86_34),
            far: rgb(0xE1_96_44),
            cream: rgb(0xFF_EE_D4),
            outline: rgb(0x47_30_22),
            pink: rgb(0xF5_A3_9B),
            eye: rgb(0xD6_8C_2F),
            blush: rgb(0xF7_A0_9A),
            pattern: CoatPattern::Tabby,
            patch: rgb(0xDC_86_34),
            accessories: AccessorySet::EMPTY,
        }
    }

    /// 设为单个小配饰 / 季节头饰（兼容既有单件调用；`None` 清空全部配饰）。
    pub const fn with_accessory(mut self, accessory: AccessoryKind) -> Self {
        self.accessories = AccessorySet::from_single(accessory);
        self
    }

    /// 设为多槽位配饰集合。
    pub const fn with_accessories(mut self, accessories: AccessorySet) -> Self {
        self.accessories = accessories;
        self
    }

    /// 叠加佩戴一件配饰（自动顶替同槽位冲突件，保留其余槽位）。
    pub const fn equip_accessory(mut self, accessory: AccessoryKind) -> Self {
        self.accessories = self.accessories.equip(accessory);
        self
    }
}

pub(crate) fn rgb(hex: u32) -> Color {
    Color::from_rgba8((hex >> 16) as u8, (hex >> 8) as u8, hex as u8, 255)
}

pub(crate) fn rgba(hex: u32, alpha: u8) -> Color {
    Color::from_rgba8((hex >> 16) as u8, (hex >> 8) as u8, hex as u8, alpha)
}

/// 保留 RGB 分量，替换颜色的 alpha 通道（0..=255）。
pub(crate) fn with_alpha(color: Color, alpha: u8) -> Color {
    let ch = |v: f32| (v * 255.0).round().clamp(0.0, 255.0) as u8;
    Color::from_rgba8(ch(color.red()), ch(color.green()), ch(color.blue()), alpha)
}
