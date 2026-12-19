//! 应用设置持久化与设置面板变更应用：`<数据根>/config/settings.toml`。
//! 管理音量、静音、漫步频率与窗顶地形开关，并在保存设置面板时统一协调大模型配置、提醒表、开机自启与实例动作。
//! 子模块导航：面板快照与提醒补丁 `settings/view.rs`、配置补丁应用 `settings/patch.rs`、多实例管理 `settings/instances.rs`、Mod 列表与操作 `settings/mods.rs`、下班与午休作息守护 `settings/off_work.rs`、Token 用量映射 `settings/token_usage.rs`、外观偏好 `settings/appearance.rs`。

use std::io;

use serde::{Deserialize, Serialize};
use whisker_core::{
    behavior::WanderFrequency,
    gaze::GazeMode,
    paths::{AppDirs, display_path},
};
pub use whisker_platform::settings::ShadowStyleSetting;

pub mod appearance;
mod instances;
pub mod mods;
pub mod off_work;
mod patch;
pub mod token_usage;
mod view;

pub use appearance::{
    DEFAULT_BUBBLE_SKIN, DEFAULT_MOONLIGHT_TINT, bubble_skin_menu_label, next_bubble_skin,
    parse_bubble_skin_setting,
};
pub use off_work::{OffWorkGate, OffWorkGuard, normalize_hhmm};

#[cfg(test)]
use instances::load_instance_cat_name;
pub use instances::{
    collect_instance_names, remove_instance_dir, save_instance_cat_name, spawn_peer_ops,
};
pub use patch::apply_patch;
#[cfg(test)]
use patch::apply_patch_with_env;
pub use view::build_view;
#[cfg(test)]
use view::{ViewEnv, build_view_at, build_view_with_env};
#[cfg(test)]
use whisker_platform::{platform::Platform, settings::SettingsPatch};

mod wander_serde {
    use serde::{Deserialize, Deserializer, Serializer, de::Error as _};
    use whisker_core::behavior::WanderFrequency;

    pub fn serialize<S: Serializer>(v: &WanderFrequency, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(v.as_str())
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<WanderFrequency, D::Error> {
        let raw = String::deserialize(d)?;
        WanderFrequency::parse(&raw)
            .ok_or_else(|| D::Error::custom(format!("wander 只认 off|rare|normal：{raw}")))
    }
}

mod gaze_mode_serde {
    use serde::{Deserialize, Deserializer, Serializer, de::Error as _};
    use whisker_core::gaze::GazeMode;

    pub fn serialize<S: Serializer>(v: &GazeMode, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(v.as_str())
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<GazeMode, D::Error> {
        let raw = String::deserialize(d)?;
        GazeMode::parse(&raw)
            .ok_or_else(|| D::Error::custom(format!("gaze_mode 只认 action|cursor：{raw}")))
    }
}

mod shadow_style_serde {
    use serde::{Deserialize, Deserializer, Serializer, de::Error as _};
    use whisker_platform::settings::ShadowStyleSetting;

    pub fn serialize<S: Serializer>(v: &ShadowStyleSetting, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(v.as_str())
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<ShadowStyleSetting, D::Error> {
        let raw = String::deserialize(d)?;
        ShadowStyleSetting::parse(&raw)
            .ok_or_else(|| D::Error::custom(format!("shadow_style 只认 dark|neutral_halo：{raw}")))
    }
}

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

mod ambient_sound_serde {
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

/// 将设置层的 `ShadowStyleSetting` 映射到渲染层的 `ShadowStyle`。
pub const fn shadow_style_to_render(
    style: ShadowStyleSetting,
) -> whisker_render::scene::ShadowStyle {
    match style {
        ShadowStyleSetting::Dark => whisker_render::scene::ShadowStyle::Dark,
        ShadowStyleSetting::NeutralHalo => whisker_render::scene::ShadowStyle::NeutralHalo,
    }
}

/// 默认番茄钟专注与休息分钟数（经典 25/5 方案）。
pub const DEFAULT_POMODORO_FOCUS_MINS: u16 = 25;
pub const DEFAULT_POMODORO_BREAK_MINS: u16 = 5;
/// 对话性格倾向默认值（粘人度 / 傲娇度 / 话痨度，范围 0..=100）。
pub const DEFAULT_PERSONALITY_CLINGINESS: u8 = 50;
pub const DEFAULT_PERSONALITY_TSUNDERE: u8 = 30;
pub const DEFAULT_PERSONALITY_CHATTINESS: u8 = 50;
/// 伴随白噪音音量默认百分比与安全范围（10..=100）。
pub const DEFAULT_AMBIENT_VOLUME: u8 = 60;
pub const MIN_AMBIENT_VOLUME: u8 = 10;
pub const MAX_AMBIENT_VOLUME: u8 = 100;
/// 默认小配饰配置值（无配饰）。
pub const DEFAULT_ACCESSORY: &str = "none";

const fn default_ambient_volume() -> u8 {
    DEFAULT_AMBIENT_VOLUME
}

fn default_accessory() -> String {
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

const fn default_pomodoro_focus_mins() -> u16 {
    DEFAULT_POMODORO_FOCUS_MINS
}

const fn default_pomodoro_break_mins() -> u16 {
    DEFAULT_POMODORO_BREAK_MINS
}

const fn default_personality_clinginess() -> u8 {
    DEFAULT_PERSONALITY_CLINGINESS
}

const fn default_personality_tsundere() -> u8 {
    DEFAULT_PERSONALITY_TSUNDERE
}

const fn default_personality_chattiness() -> u8 {
    DEFAULT_PERSONALITY_CHATTINESS
}

/// 将性格倾向数值安全钳制到 `0..=100`。
pub const fn clamp_personality_trait(val: u8) -> u8 {
    if val > 100 { 100 } else { val }
}

/// 将番茄钟分钟数安全钳制到核心允许范围（`1..=180`）。
pub const fn clamp_pomodoro_minutes(mins: u16) -> u16 {
    if mins < whisker_core::pomodoro::MIN_MINUTES {
        whisker_core::pomodoro::MIN_MINUTES
    } else if mins > whisker_core::pomodoro::MAX_MINUTES {
        whisker_core::pomodoro::MAX_MINUTES
    } else {
        mins
    }
}

/// `settings.toml` 的内容。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AppSettings {
    /// 音量百分比，0 到 100。
    pub volume: u8,
    /// 是否静音。
    pub muted: bool,
    /// 自主散步频率：off | rare | normal。
    #[serde(with = "wander_serde")]
    pub wander: WanderFrequency,
    /// 是否启用窗口顶边单向平台与 100ms 快通道跟踪（旧配置缺省时为 `true`）。
    pub window_terrain: bool,
    /// 是否开启免打扰模式（仅在固定位置周边小段空白地活动）。
    pub do_not_disturb: bool,
    /// 眼神驱动模式：action | cursor（调试开关，默认 action）。
    #[serde(with = "gaze_mode_serde")]
    pub gaze_mode: GazeMode,
    /// 窗后阴影样式：dark | neutral_halo（旧配置缺省为 dark，兼容既有快照）。
    #[serde(with = "shadow_style_serde")]
    pub shadow_style: ShadowStyleSetting,
    /// 番茄钟专注时长（分钟，默认 25，读盘/落盘均钳制在 1..=180）。
    #[serde(default = "default_pomodoro_focus_mins")]
    pub pomodoro_focus_mins: u16,
    /// 番茄钟休息时长（分钟，默认 5，读盘/落盘均钳制在 1..=180）。
    #[serde(default = "default_pomodoro_break_mins")]
    pub pomodoro_break_mins: u16,
    /// 对话性格倾向：粘人度（0..=100，默认 50）。
    #[serde(default = "default_personality_clinginess")]
    pub personality_clinginess: u8,
    /// 对话性格倾向：傲娇度（0..=100，默认 30）。
    #[serde(default = "default_personality_tsundere")]
    pub personality_tsundere: u8,
    /// 对话性格倾向：话痨度（0..=100，默认 50）。
    #[serde(default = "default_personality_chattiness")]
    pub personality_chattiness: u8,
    /// 伴随白噪音模式：off | purr | rain | sunbeam | auto（默认 off）。
    #[serde(default, with = "ambient_sound_serde")]
    pub ambient_sound: AmbientSoundSetting,
    /// 伴随白噪音相对音量百分比（10..=100，默认 60）。
    #[serde(default = "default_ambient_volume")]
    pub ambient_volume: u8,
    /// 是否在番茄钟专注期自动开启伴随白噪音、休息或结束时自动停播（默认 false）。
    #[serde(default)]
    pub ambient_follow_pomodoro: bool,
    /// 下班或午休催收工目标时间（严格 `HH:MM`，合法 `00:00..=23:59`，默认 None）。
    #[serde(default)]
    pub off_work_hhmm: Option<String>,
    /// 小配饰：none | bowtie | scarf | straw-hat | star-clip（默认 none）。
    #[serde(default = "default_accessory")]
    pub accessory: String,
    /// 气泡微边框皮肤：default | warm-note | starlight（默认 default）。
    #[serde(default = "appearance::default_bubble_skin")]
    pub bubble_skin: String,
    /// 深夜月光柔化开关（默认 false，0-diff）。
    #[serde(default = "appearance::default_moonlight_tint")]
    pub moonlight_tint: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            volume: 80,
            muted: false,
            wander: WanderFrequency::default(),
            window_terrain: true,
            do_not_disturb: false,
            gaze_mode: GazeMode::default(),
            shadow_style: ShadowStyleSetting::default(),
            pomodoro_focus_mins: DEFAULT_POMODORO_FOCUS_MINS,
            pomodoro_break_mins: DEFAULT_POMODORO_BREAK_MINS,
            personality_clinginess: DEFAULT_PERSONALITY_CLINGINESS,
            personality_tsundere: DEFAULT_PERSONALITY_TSUNDERE,
            personality_chattiness: DEFAULT_PERSONALITY_CHATTINESS,
            ambient_sound: AmbientSoundSetting::Off,
            ambient_volume: DEFAULT_AMBIENT_VOLUME,
            ambient_follow_pomodoro: false,
            off_work_hhmm: None,
            accessory: DEFAULT_ACCESSORY.to_string(),
            bubble_skin: DEFAULT_BUBBLE_SKIN.to_string(),
            moonlight_tint: DEFAULT_MOONLIGHT_TINT,
        }
    }
}

impl AppSettings {
    /// 实际生效的音量（静音时为 0，否则钳制在 0..=100）。
    pub fn effective_volume(&self) -> u8 {
        if self.muted { 0 } else { self.volume.min(100) }
    }

    /// 按当前持久化配置生成已钳制的番茄钟时长配置。
    pub const fn pomodoro_config(&self) -> whisker_core::pomodoro::PomodoroConfig {
        whisker_core::pomodoro::PomodoroConfig::new(
            self.pomodoro_focus_mins,
            self.pomodoro_break_mins,
        )
    }

    /// 解析当前持久化的小配饰枚举（异常值安全回退为无配饰）。
    pub fn accessory_kind(&self) -> whisker_render::AccessoryKind {
        parse_accessory(&self.accessory).unwrap_or(whisker_render::AccessoryKind::None)
    }

    /// 解析当前持久化的气泡皮肤枚举（异常值安全回退为默认皮肤）。
    pub fn bubble_skin_kind(&self) -> whisker_render::BubbleSkin {
        parse_bubble_skin_setting(&self.bubble_skin).unwrap_or(whisker_render::BubbleSkin::Default)
    }
}

/// `<数据根>/config/settings.toml` 路径。
pub fn path(dirs: &AppDirs) -> std::path::PathBuf {
    dirs.config_dir().join("settings.toml")
}

/// 读取 `<数据根>/config/settings.toml`，文件不存在返回默认值。
pub fn load(dirs: &AppDirs) -> io::Result<AppSettings> {
    let path = path(dirs);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(AppSettings::default()),
        Err(e) => return Err(e),
    };
    let mut parsed: AppSettings = toml::from_str(&text).map_err(|e| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("{} 读不出来：{e}", display_path(&path)),
        )
    })?;
    if parsed.volume > 100 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "{} 的 volume 超出 0..=100：{}",
                display_path(&path),
                parsed.volume
            ),
        ));
    }
    parsed.pomodoro_focus_mins = clamp_pomodoro_minutes(parsed.pomodoro_focus_mins);
    parsed.pomodoro_break_mins = clamp_pomodoro_minutes(parsed.pomodoro_break_mins);
    parsed.personality_clinginess = clamp_personality_trait(parsed.personality_clinginess);
    parsed.personality_tsundere = clamp_personality_trait(parsed.personality_tsundere);
    parsed.personality_chattiness = clamp_personality_trait(parsed.personality_chattiness);
    parsed.ambient_volume = clamp_ambient_volume(parsed.ambient_volume);
    if let Some(raw) = parsed.off_work_hhmm.as_deref() {
        if raw.trim().is_empty() {
            parsed.off_work_hhmm = None;
        } else if let Some(norm) = normalize_hhmm(raw) {
            parsed.off_work_hhmm = Some(norm);
        } else {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!(
                    "{} 的 off_work_hhmm 格式须为 HH:MM（00:00..=23:59）：{raw}",
                    display_path(&path)
                ),
            ));
        }
    }
    if let Some(kind) = parse_accessory(&parsed.accessory) {
        parsed.accessory = kind.as_str().to_string();
    } else {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "{} 的 accessory 只认 none|bowtie|scarf|straw-hat|star-clip：{}",
                display_path(&path),
                parsed.accessory
            ),
        ));
    }
    parsed.bubble_skin = appearance::normalize_bubble_skin_or_err(
        &parsed.bubble_skin,
        io::ErrorKind::InvalidData,
        &format!("{} 的 ", display_path(&path)),
    )?;
    Ok(parsed)
}

/// 唯一临时文件 + 落盘同步 + Windows 共享冲突重试的原子写入，失败时自动清理临时文件。
pub fn atomic_write(path: &std::path::Path, bytes: &[u8]) -> io::Result<()> {
    use std::io::Write as _;
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = path.with_extension(format!("tmp-{}-{seq}", std::process::id()));
    struct TmpGuard(std::path::PathBuf, bool);
    impl Drop for TmpGuard {
        fn drop(&mut self) {
            if !self.1 {
                let _ = std::fs::remove_file(&self.0);
            }
        }
    }
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    let mut guard = TmpGuard(tmp.clone(), false);
    let mut file = std::fs::File::create(&tmp)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    for attempt in 0..8u32 {
        match std::fs::rename(&tmp, path) {
            Ok(()) => {
                guard.1 = true;
                return Ok(());
            }
            Err(e) if matches!(e.raw_os_error(), Some(5 | 32)) && attempt < 7 => {
                std::thread::sleep(std::time::Duration::from_millis(15));
            }
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::other("原子替换配置文件失败"))
}

/// 校验并原子保存 `<数据根>/config/settings.toml`。
pub fn save(dirs: &AppDirs, settings: &AppSettings) -> io::Result<()> {
    if settings.volume > 100 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("音量要在 0 到 100 之间：{}", settings.volume),
        ));
    }
    std::fs::create_dir_all(dirs.config_dir())?;
    let path = path(dirs);
    let mut normalized = settings.clone();
    normalized.pomodoro_focus_mins = clamp_pomodoro_minutes(normalized.pomodoro_focus_mins);
    normalized.pomodoro_break_mins = clamp_pomodoro_minutes(normalized.pomodoro_break_mins);
    normalized.personality_clinginess = clamp_personality_trait(normalized.personality_clinginess);
    normalized.personality_tsundere = clamp_personality_trait(normalized.personality_tsundere);
    normalized.personality_chattiness = clamp_personality_trait(normalized.personality_chattiness);
    normalized.ambient_volume = clamp_ambient_volume(normalized.ambient_volume);
    if let Some(raw) = normalized.off_work_hhmm.as_deref() {
        if raw.trim().is_empty() {
            normalized.off_work_hhmm = None;
        } else if let Some(norm) = normalize_hhmm(raw) {
            normalized.off_work_hhmm = Some(norm);
        } else {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("off_work_hhmm 格式须为 HH:MM（00:00..=23:59）：{raw}"),
            ));
        }
    }
    if let Some(kind) = parse_accessory(&normalized.accessory) {
        normalized.accessory = kind.as_str().to_string();
    } else {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "accessory 只认 none|bowtie|scarf|straw-hat|star-clip：{}",
                normalized.accessory
            ),
        ));
    }
    normalized.bubble_skin = appearance::normalize_bubble_skin_or_err(
        &normalized.bubble_skin,
        io::ErrorKind::InvalidInput,
        "",
    )?;
    let body = toml::to_string_pretty(&normalized)
        .map_err(|e| io::Error::other(format!("序列化 settings.toml 失败：{e}")))?;
    atomic_write(&path, body.as_bytes())
}

#[cfg(test)]
mod tests;
