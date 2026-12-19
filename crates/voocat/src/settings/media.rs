//! 应用设置中的伴随白噪音模式、音量档位与小配饰选项解析及 serde 适配。

/// 伴随白噪音持久化配置模式：`off | purr | rain | sunbeam | auto`。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum AmbientSoundSetting {
    #[default]
    Off,
    Purr,
    Rain,
    Sunbeam,
    Auto,
}

impl AmbientSoundSetting {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Purr => "purr",
            Self::Rain => "rain",
            Self::Sunbeam => "sunbeam",
            Self::Auto => "auto",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim() {
            "off" => Some(Self::Off),
            "purr" => Some(Self::Purr),
            "rain" => Some(Self::Rain),
            "sunbeam" => Some(Self::Sunbeam),
            "auto" => Some(Self::Auto),
            _ => None,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Off => "关",
            Self::Purr => "呼噜",
            Self::Rain => "细雨",
            Self::Sunbeam => "暖阳",
            Self::Auto => "随天气",
        }
    }

    pub const fn next(self) -> Self {
        match self {
            Self::Off => Self::Purr,
            Self::Purr => Self::Rain,
            Self::Rain => Self::Sunbeam,
            Self::Sunbeam => Self::Auto,
            Self::Auto => Self::Off,
        }
    }

    /// 按当前桌面微天气解析实际应合成的伴随环境音类型。
    pub const fn resolve_kind(
        self,
        weather: whisker_core::event::WeatherKind,
    ) -> whisker_platform::sound::AmbientSoundKind {
        use whisker_core::event::WeatherKind;
        use whisker_platform::sound::AmbientSoundKind;
        match self {
            Self::Off => AmbientSoundKind::Off,
            Self::Purr => AmbientSoundKind::Purr,
            Self::Rain => AmbientSoundKind::Rain,
            Self::Sunbeam => AmbientSoundKind::Sunbeam,
            Self::Auto => match weather {
                WeatherKind::Clear => AmbientSoundKind::Off,
                WeatherKind::Sunbeam => AmbientSoundKind::Sunbeam,
                WeatherKind::Rain => AmbientSoundKind::Rain,
                WeatherKind::Snow | WeatherKind::Leaves => AmbientSoundKind::Purr,
            },
        }
    }
}

pub(super) mod ambient_sound_serde {
    use serde::{Deserialize, Deserializer, Serializer, de::Error as _};

    use super::AmbientSoundSetting;

    pub fn serialize<S: Serializer>(v: &AmbientSoundSetting, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(v.as_str())
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<AmbientSoundSetting, D::Error> {
        let raw = String::deserialize(d)?;
        AmbientSoundSetting::parse(&raw).ok_or_else(|| {
            D::Error::custom(format!(
                "ambient_sound 只认 off|purr|rain|sunbeam|auto：{raw}"
            ))
        })
    }
}

/// 伴随白噪音音量默认百分比与安全范围（10..=100）。
pub const DEFAULT_AMBIENT_VOLUME: u8 = 60;
pub const MIN_AMBIENT_VOLUME: u8 = 10;
pub const MAX_AMBIENT_VOLUME: u8 = 100;
/// 默认小配饰配置值（无配饰）。
pub const DEFAULT_ACCESSORY: &str = "none";

pub(super) const fn default_ambient_volume() -> u8 {
    DEFAULT_AMBIENT_VOLUME
}

pub(super) fn default_accessory() -> String {
    DEFAULT_ACCESSORY.to_string()
}

/// 严格解析持久化配饰键名：`none | bowtie | scarf | straw-hat | star-clip`。
pub fn parse_accessory(raw: &str) -> Option<whisker_render::AccessoryKind> {
    match raw.trim() {
        "none" => Some(whisker_render::AccessoryKind::None),
        "bowtie" => Some(whisker_render::AccessoryKind::Bowtie),
        "scarf" => Some(whisker_render::AccessoryKind::Scarf),
        "straw-hat" => Some(whisker_render::AccessoryKind::StrawHat),
        "star-clip" => Some(whisker_render::AccessoryKind::StarClip),
        _ => None,
    }
}

/// 按 `无 → 酒红领结 → 暖冬围巾 → 夏日草帽 → 星光发夹 → 无` 顺序循环切换配饰。
pub const fn next_accessory(cur: whisker_render::AccessoryKind) -> whisker_render::AccessoryKind {
    use whisker_render::AccessoryKind;
    match cur {
        AccessoryKind::None => AccessoryKind::Bowtie,
        AccessoryKind::Bowtie => AccessoryKind::Scarf,
        AccessoryKind::Scarf => AccessoryKind::StrawHat,
        AccessoryKind::StrawHat => AccessoryKind::StarClip,
        AccessoryKind::StarClip => AccessoryKind::None,
    }
}

/// 将配饰枚举映射为右键菜单项短文案。
pub const fn accessory_menu_label(kind: whisker_render::AccessoryKind) -> &'static str {
    match kind {
        whisker_render::AccessoryKind::None => "无",
        other => other.label_zh(),
    }
}

/// 将伴随白噪音音量安全钳制到 `10..=100`。
pub const fn clamp_ambient_volume(vol: u8) -> u8 {
    if vol < MIN_AMBIENT_VOLUME {
        MIN_AMBIENT_VOLUME
    } else if vol > MAX_AMBIENT_VOLUME {
        MAX_AMBIENT_VOLUME
    } else {
        vol
    }
}

/// 将伴随白噪音音量映射为右键菜单轻档位标签（低 / 中 / 高）。
pub const fn ambient_volume_preset_label(vol: u8) -> &'static str {
    let v = clamp_ambient_volume(vol);
    if v <= 45 {
        "低"
    } else if v <= 72 {
        "中"
    } else {
        "高"
    }
}

/// 按 `35% -> 60% -> 85% -> 35%` 顺序循环切换伴随白噪音音量档位。
pub const fn next_ambient_volume_preset(vol: u8) -> u8 {
    let v = clamp_ambient_volume(vol);
    if v <= 45 {
        60
    } else if v <= 72 {
        85
    } else {
        35
    }
}
