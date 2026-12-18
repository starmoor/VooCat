//! 应用设置持久化与设置面板变更应用：`<数据根>/config/settings.toml`。
//! 管理音量、静音、漫步频率与窗顶地形开关，并在保存设置面板时统一协调大模型配置、提醒表、开机自启与实例动作。
//! 子模块导航：面板快照与提醒补丁 `settings/view.rs`、多实例管理 `settings/instances.rs`、Mod 列表与操作 `settings/mods.rs`、Token 用量映射 `settings/token_usage.rs`。

use std::{io, path::Path};

use serde::{Deserialize, Serialize};
use whisker_core::{
    behavior::WanderFrequency,
    gaze::GazeMode,
    paths::{AppDirs, current_exe_dir, display_path},
};
pub use whisker_platform::settings::ShadowStyleSetting;
use whisker_platform::{platform::Platform, settings::SettingsPatch};

mod instances;
pub mod mods;
pub mod token_usage;
mod view;

#[cfg(test)]
use instances::load_instance_cat_name;
pub use instances::{
    collect_instance_names, remove_instance_dir, save_instance_cat_name, spawn_peer_ops,
};
pub use view::build_view;
#[cfg(test)]
use view::{ViewEnv, build_view_at, build_view_with_env};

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

/// 将设置层的 `ShadowStyleSetting` 映射到渲染层的 `ShadowStyle`。
pub const fn shadow_style_to_render(
    style: ShadowStyleSetting,
) -> whisker_render::scene::ShadowStyle {
    match style {
        ShadowStyleSetting::Dark => whisker_render::scene::ShadowStyle::Dark,
        ShadowStyleSetting::NeutralHalo => whisker_render::scene::ShadowStyle::NeutralHalo,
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
        }
    }
}

impl AppSettings {
    /// 实际生效的音量（静音时为 0，否则钳制在 0..=100）。
    pub fn effective_volume(&self) -> u8 {
        if self.muted { 0 } else { self.volume.min(100) }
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
    let parsed: AppSettings = toml::from_str(&text).map_err(|e| {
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
    let body = toml::to_string_pretty(settings)
        .map_err(|e| io::Error::other(format!("序列化 settings.toml 失败：{e}")))?;
    atomic_write(&path, body.as_bytes())
}

/// 设置面板变更应用后的汇总结果。
#[derive(Debug, Default)]
pub struct ApplyOutcome {
    pub settings: AppSettings,
    pub llm_changed: bool,
    pub reminders_changed: bool,
    pub data_dir_saved: bool,
    pub warnings: Vec<String>,
}

/// 把设置面板返回的变更集落盘，返回需要运行时热重载或执行的后续信号。
/// 单项失败记进 warnings，不阻止其余已确认项生效。
pub fn apply_patch(
    dirs: &AppDirs,
    platform: &dyn Platform,
    current: &AppSettings,
    patch: &SettingsPatch,
) -> ApplyOutcome {
    let env_override = patch.data_dir.is_some() && AppDirs::is_env_override();
    let exe_dir = (patch.data_dir.is_some() && !env_override)
        .then(current_exe_dir)
        .flatten();
    apply_patch_with_env(
        dirs,
        platform,
        current,
        patch,
        exe_dir.as_deref(),
        env_override,
    )
}

fn apply_patch_with_env(
    dirs: &AppDirs,
    platform: &dyn Platform,
    current: &AppSettings,
    patch: &SettingsPatch,
    exe_dir: Option<&Path>,
    env_override: bool,
) -> ApplyOutcome {
    let mut load_warning = None;
    let existing = match load(dirs) {
        Ok(s) => s,
        Err(e) => {
            let kept = if e.kind() == io::ErrorKind::InvalidData {
                let msg = crate::crash::quarantine_broken(&path(dirs));
                format!("；{msg}")
            } else {
                String::new()
            };
            load_warning = Some(format!(
                "读取既有设置失败，窗顶地形沿用当前内存值：{e}{kept}"
            ));
            current.clone()
        }
    };
    let mut outcome = ApplyOutcome {
        settings: AppSettings {
            volume: patch.volume.min(100),
            muted: patch.muted,
            wander: patch.wander,
            window_terrain: existing.window_terrain,
            do_not_disturb: patch.do_not_disturb,
            gaze_mode: existing.gaze_mode,
            shadow_style: patch.shadow_style,
        },
        ..Default::default()
    };
    if let Some(w) = load_warning {
        outcome.warnings.push(w);
    }

    if let Err(e) = save(dirs, &outcome.settings) {
        outcome.warnings.push(format!("保存应用设置失败：{e}"));
    }

    let llm_cfg = crate::llm_config::LlmConfig {
        enabled: Some(patch.llm_enabled),
        provider: patch.llm_provider.clone(),
        model: (!patch.llm_model.trim().is_empty()).then(|| patch.llm_model.trim().to_string()),
        api_key: patch.llm_api_key.clone(),
        base_url: (!patch.llm_base_url.trim().is_empty())
            .then(|| patch.llm_base_url.trim().to_string()),
    };
    match crate::llm_config::save(dirs, &llm_cfg, true) {
        Ok(()) => outcome.llm_changed = true,
        Err(e) => outcome.warnings.push(format!("保存大模型配置失败：{e}")),
    }

    if let Err(e) = platform.set_autostart(patch.autostart) {
        outcome.warnings.push(format!("更新开机自启失败：{e}"));
    }

    if let Some(raw_dir) = patch.data_dir.as_deref() {
        if env_override {
            outcome
                .warnings
                .push("当前受环境变量 VOOCAT_HOME 覆盖，未保存自定义数据目录".to_string());
        } else if let Some(exe) = exe_dir {
            match crate::data_dir::save_pointer(exe, raw_dir) {
                Ok(_) => outcome.data_dir_saved = true,
                Err(e) => outcome.warnings.push(format!("保存数据目录设置失败：{e}")),
            }
        } else {
            outcome
                .warnings
                .push("无法定位程序所在目录，未保存自定义数据目录".to_string());
        }
    }

    if !patch.add_reminders.is_empty()
        || !patch.remove_reminder_ids.is_empty()
        || !patch.set_reminder_enabled.is_empty()
        || patch.prune_done_reminders
    {
        match view::apply_reminders_patch(dirs, patch) {
            Ok(()) => outcome.reminders_changed = true,
            Err(w) => outcome.warnings.push(w),
        }
    }

    outcome
}

#[cfg(test)]
mod tests;
