//! 退出演出视觉主题枚举、字符串解析、对应舞台道具映射与时段权重随机选择。

use crate::stage_prop::PropKind;

/// 退出演出可选视觉主题（`ID-30`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DepartTheme {
    /// 默认暖色小木门（推门步入并轻声合门）。
    #[default]
    Door,
    /// 软边毛毡猫窝（步入蜷缩盖被小睡后柔和收起）。
    CatBed,
    /// 瓦楞纸箱（箱盖敞开、纵身钻入后盒盖合拢）。
    CardboardBox,
}

impl DepartTheme {
    /// 按标识字符串解析主题名称（供 CLI 预览或配置解析使用）。
    pub fn from_str_id(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "door" | "depart" => Some(Self::Door),
            "bed" | "cat-bed" | "catbed" | "nest" | "depart-bed" => Some(Self::CatBed),
            "box" | "cardboard" | "cardboard-box" | "cardboardbox" | "depart-box" => {
                Some(Self::CardboardBox)
            }
            _ => None,
        }
    }

    /// 对应的舞台道具类型。
    pub const fn prop_kind(self) -> PropKind {
        match self {
            Self::Door => PropKind::Door,
            Self::CatBed => PropKind::DepartBed,
            Self::CardboardBox => PropKind::DepartBox,
        }
    }

    /// 按可选本地小时（`0..=23`）与确定性种子选择退出主题（零 OS 依赖、不直接读系统时钟）。
    /// 夜间（`22..=23` 或 `0..=5`）倾向钻猫窝，白天倾向小木门与纸箱，无时段信息时三者均等随机。
    pub fn pick(local_hour: Option<u8>, seed: u64) -> Self {
        let mut s = seed ^ 0x9E37_79B9_7F4A_7C15;
        let roll = (crate::xorshift64(&mut s) % 100) as u8;
        match local_hour.map(|h| h % 24) {
            Some(h) if !(6..22).contains(&h) => {
                if roll < 70 {
                    Self::CatBed
                } else if roll < 85 {
                    Self::Door
                } else {
                    Self::CardboardBox
                }
            }
            Some(_) => {
                if roll < 45 {
                    Self::Door
                } else if roll < 85 {
                    Self::CardboardBox
                } else {
                    Self::CatBed
                }
            }
            None => match roll % 3 {
                0 => Self::Door,
                1 => Self::CatBed,
                _ => Self::CardboardBox,
            },
        }
    }
}
