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

/// 严格解析单个持久化配饰键名：`none | bowtie | scarf | straw-hat | star-clip | glasses`。
pub fn parse_accessory(raw: &str) -> Option<whisker_render::AccessoryKind> {
    match raw.trim() {
        "none" => Some(whisker_render::AccessoryKind::None),
        "bowtie" => Some(whisker_render::AccessoryKind::Bowtie),
        "scarf" => Some(whisker_render::AccessoryKind::Scarf),
        "straw-hat" => Some(whisker_render::AccessoryKind::StrawHat),
        "star-clip" => Some(whisker_render::AccessoryKind::StarClip),
        "glasses" => Some(whisker_render::AccessoryKind::Glasses),
        "santa-hat" => Some(whisker_render::AccessoryKind::SantaHat),
        _ => None,
    }
}

/// 严格解析逗号分隔的多槽位配饰字符串（如 `"none"`、`"scarf"`、`"scarf,straw-hat,glasses"`）。
pub fn parse_accessory_set(raw: &str) -> Option<whisker_render::AccessorySet> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let mut set = whisker_render::AccessorySet::EMPTY;
    let mut saw_token = false;
    for part in trimmed.split(',') {
        let kind = parse_accessory(part)?;
        saw_token = true;
        if kind != whisker_render::AccessoryKind::None {
            set = set.equip(kind);
        }
    }
    saw_token.then_some(set)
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
