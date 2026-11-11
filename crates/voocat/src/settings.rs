//! 应用设置持久化与设置面板变更应用：`<数据根>/config/settings.toml`。
//! 管理音量、静音、漫步频率与窗顶地形开关，并在保存设置面板时统一协调大模型配置、提醒表、开机自启与实例动作。

use std::{io, path::Path};

use serde::{Deserialize, Serialize};
use whisker_core::{
    behavior::WanderFrequency,
    gaze::GazeMode,
    paths::{AppDirs, current_exe_dir, display_path, probe_dir_writable},
};
use whisker_platform::{
    platform::Platform,
    settings::{ReminderView, SettingsPatch, SettingsView},
};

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

/// 组装设置面板需要的完整当前状态快照。
pub fn build_view(
    dirs: &AppDirs,
    platform: &dyn Platform,
    current_settings: &AppSettings,
    current_id: &str,
) -> SettingsView {
    let env_override = AppDirs::is_env_override();
    let exe_dir = (!env_override).then(current_exe_dir).flatten();
    let exe_writable = exe_dir.as_deref().is_some_and(probe_dir_writable);
    build_view_with_env(
        dirs,
        platform,
        current_settings,
        current_id,
        exe_dir.as_deref(),
        env_override,
        exe_writable,
    )
}

fn build_view_with_env(
    dirs: &AppDirs,
    platform: &dyn Platform,
    current_settings: &AppSettings,
    current_id: &str,
    exe_dir: Option<&Path>,
    data_dir_overridden: bool,
    data_dir_writable: bool,
) -> SettingsView {
    let raw_llm = crate::llm_config::load_raw(dirs).unwrap_or_default();
    let llm_has_key = crate::llm_config::has_configured_key(&raw_llm);
    let llm_enabled = raw_llm.enabled.unwrap_or(llm_has_key);
    let llm_provider = if raw_llm.provider.trim().is_empty() {
        "glm".to_string()
    } else {
        raw_llm.provider.clone()
    };
    let autostart = platform.autostart_status().unwrap_or(false);
    let reminders_path = dirs.config_dir().join("reminders.json");
    let reminders = crate::reminders::load(&reminders_path)
        .unwrap_or_default()
        .into_iter()
        .map(|entry| {
            let window = entry.view_window();
            ReminderView {
                id: entry.id,
                text: entry.text,
                every_minutes: (entry.every_ms / 60_000).max(1),
                window,
            }
        })
        .collect();
    let instances = crate::instances::list_instances(dirs, Some(current_id));
    let pending_data_dir = if data_dir_overridden {
        None
    } else {
        exe_dir.and_then(|exe| crate::data_dir::pending_pointer(exe, &dirs.home))
    };
    SettingsView {
        llm_enabled,
        llm_provider,
        llm_model: raw_llm.model.unwrap_or_default(),
        llm_base_url: raw_llm.base_url.unwrap_or_default(),
        llm_has_key,
        volume: current_settings.volume,
        muted: current_settings.muted,
        autostart,
        wander: current_settings.wander,
        do_not_disturb: current_settings.do_not_disturb,
        gaze_mode: current_settings.gaze_mode,
        data_dir: dirs.home.to_string_lossy().into_owned(),
        data_dir_overridden,
        data_dir_writable,
        pending_data_dir,
        reminders,
        instances,
    }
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

    if !patch.add_reminders.is_empty() || !patch.remove_reminder_ids.is_empty() {
        let reminders_path = dirs.config_dir().join("reminders.json");
        let res = crate::reminders::update(&reminders_path, |entries| {
            if !patch.remove_reminder_ids.is_empty() {
                entries.retain(|e| !patch.remove_reminder_ids.iter().any(|id| id == &e.id));
            }
            for item in &patch.add_reminders {
                let text = crate::reminders::clean_text(&item.text);
                if text.is_empty() {
                    continue;
                }
                let id = crate::reminders::fresh_id(entries);
                match whisker_platform::settings::parse_new_reminder_kind(item) {
                    whisker_platform::settings::ReminderKind::Daily { at } => {
                        if crate::reminders::parse_clock(&at).is_some() {
                            entries.push(crate::reminders::ReminderEntry::new_daily(id, text, at));
                        }
                    }
                    whisker_platform::settings::ReminderKind::Once {
                        label,
                        at_unix_ms,
                        done,
                    } => {
                        if at_unix_ms > 0 {
                            entries.push(crate::reminders::ReminderEntry::new_once(
                                id, text, at_unix_ms, label, done,
                            ));
                        }
                    }
                    whisker_platform::settings::ReminderKind::Interval {
                        every_minutes, ..
                    } => {
                        if !(1..=1440).contains(&every_minutes) {
                            continue;
                        }
                        let (from, to) = match (&item.from, &item.to) {
                            (Some(f), Some(t))
                                if crate::reminders::parse_clock(f).is_some()
                                    && crate::reminders::parse_clock(t).is_some() =>
                            {
                                (Some(f.clone()), Some(t.clone()))
                            }
                            _ => (None, None),
                        };
                        entries.push(crate::reminders::ReminderEntry {
                            id,
                            text,
                            every_ms: every_minutes * 60_000,
                            from,
                            to,
                        });
                    }
                }
            }
            Ok(())
        });
        match res {
            Ok(()) => outcome.reminders_changed = true,
            Err(e) => outcome.warnings.push(format!("更新定时提醒失败：{e}")),
        }
    }

    outcome
}

/// 读取指定实例 `instances/<id>/config/persona.toml` 中的猫名；无独立配置时对当前实例回退内存名。
pub fn load_instance_cat_name(
    dirs: &AppDirs,
    id: &str,
    fallback_self_name: Option<&str>,
) -> String {
    if !whisker_core::paths::is_safe_id(id) {
        return String::new();
    }
    let path = dirs.instance_dir(id).join("config").join("persona.toml");
    if let Ok(text) = std::fs::read_to_string(&path)
        && let Ok(table) = text.parse::<toml::Table>()
        && let Some(name) = table.get("name").and_then(toml::Value::as_str)
    {
        let trimmed = name.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    fallback_self_name
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or_default()
        .to_string()
}

/// 汇总设置面板「实例管理」需要的 `(instance_id, cat_name)` 映射。
pub fn collect_instance_names(
    dirs: &AppDirs,
    instances: &[whisker_platform::settings::InstanceView],
    self_id: &str,
    self_name: &str,
) -> Vec<(String, String)> {
    instances
        .iter()
        .map(|it| {
            let fallback = (it.id == self_id).then_some(self_name);
            let name = load_instance_cat_name(dirs, &it.id, fallback);
            (it.id.clone(), name)
        })
        .collect()
}

/// 原子更新指定实例 `instances/<id>/config/persona.toml` 的 `name`（保留 `traits`）；
/// 修改当前实例时同步写入全局 `config/persona.toml` 以与启动加载保持一致。
pub fn save_instance_cat_name(
    dirs: &AppDirs,
    id: &str,
    name: &str,
    is_self: bool,
) -> io::Result<()> {
    if !whisker_core::paths::is_safe_id(id) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "非法实例 ID"));
    }
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "猫名不能为空"));
    }
    let path = dirs.instance_dir(id).join("config").join("persona.toml");
    let mut table = match std::fs::read_to_string(&path) {
        Ok(text) => text.parse::<toml::Table>().unwrap_or_default(),
        Err(_) => toml::Table::new(),
    };
    table.insert("name".into(), toml::Value::String(trimmed.to_string()));
    let body = toml::to_string_pretty(&table)
        .map_err(|e| io::Error::other(format!("序列化实例 persona.toml 失败：{e}")))?;
    atomic_write(&path, body.as_bytes())?;
    if is_self {
        crate::onboard::save_name(dirs, trimmed)?;
    }
    Ok(())
}

/// 删除指定实例的档案目录与同伴心跳；若全部实例均已清空则移除开箱进度标记。
pub fn remove_instance_dir(dirs: &AppDirs, id: &str) -> io::Result<()> {
    if !whisker_core::paths::is_safe_id(id) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "非法实例 ID"));
    }
    let dir = dirs.instance_dir(id);
    if dir.exists() {
        std::fs::remove_dir_all(&dir)?;
    }
    let _ = std::fs::remove_file(dirs.shared_dir().join("peers").join(format!("{id}.json")));
    let any_left = std::fs::read_dir(dirs.home.join("instances"))
        .into_iter()
        .flatten()
        .flatten()
        .any(|e| {
            e.path().is_dir()
                && e.file_name()
                    .to_str()
                    .is_some_and(whisker_core::paths::is_safe_id)
        });
    if !any_left {
        let _ = std::fs::remove_file(dirs.config_dir().join("onboard.json"));
    }
    Ok(())
}

/// 异步执行跨实例停止与目录删除操作，避免阻塞设置面板关闭后的 UI 主循环。
pub fn spawn_peer_ops(
    platform: &std::sync::Arc<dyn Platform>,
    dirs: &AppDirs,
    stop_peers: Vec<String>,
    del_peers: Vec<String>,
) {
    if stop_peers.is_empty() && del_peers.is_empty() {
        return;
    }
    let (platform, dirs) = (std::sync::Arc::clone(platform), dirs.clone());
    let _ = std::thread::Builder::new()
        .name("voocat-peer-ops".into())
        .spawn(move || {
            for id in stop_peers {
                let _ = crate::instances::stop_instance(platform.as_ref(), &id);
            }
            for id in del_peers {
                let _ = crate::instances::stop_instance(platform.as_ref(), &id);
                for _ in 0..5 {
                    if remove_instance_dir(&dirs, &id).is_ok() {
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(120));
                }
            }
        });
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod instance_name_tests {
    use super::*;

    #[test]
    fn per_instance_cat_name_roundtrip_preserves_traits_and_guards_id() {
        let dir = std::env::temp_dir().join(format!("voocat-r11-inst-name-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let dirs = AppDirs { home: dir.clone() };
        dirs.ensure().unwrap();
        let cfg = dirs.instance_dir("cat-2").join("config");
        std::fs::create_dir_all(&cfg).unwrap();
        std::fs::write(
            cfg.join("persona.toml"),
            "name = \"旧名\"\ntraits = \"粘人\"\n",
        )
        .unwrap();

        assert_eq!(load_instance_cat_name(&dirs, "cat-2", None), "旧名");
        assert_eq!(load_instance_cat_name(&dirs, "cat-1", Some("小橘")), "小橘");
        assert!(save_instance_cat_name(&dirs, "../bad", "猫", false).is_err());

        save_instance_cat_name(&dirs, "cat-2", "橘子", false).unwrap();
        let peer_toml = std::fs::read_to_string(cfg.join("persona.toml")).unwrap();
        assert!(peer_toml.contains("橘子") && peer_toml.contains("粘人"));
        assert_eq!(load_instance_cat_name(&dirs, "cat-2", None), "橘子");

        save_instance_cat_name(&dirs, "cat-1", "团子", true).unwrap();
        assert_eq!(load_instance_cat_name(&dirs, "cat-1", None), "团子");
        let global_toml = std::fs::read_to_string(dirs.config_dir().join("persona.toml")).unwrap();
        assert!(global_toml.contains("团子"));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
