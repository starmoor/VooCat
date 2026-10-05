//! 应用设置持久化与设置面板变更应用：`<数据根>/config/settings.toml`。
//! 管理音量、静音、漫步频率与窗顶地形开关，并在保存设置面板时统一协调大模型配置、提醒表、开机自启与实例动作。

use std::io;

use serde::{Deserialize, Serialize};
use whisker_core::{
    behavior::WanderFrequency,
    gaze::GazeMode,
    paths::{AppDirs, display_path},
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
            let window = match (entry.from, entry.to) {
                (Some(f), Some(t)) => Some(format!("{f}-{t}")),
                _ => None,
            };
            ReminderView {
                id: entry.id,
                text: entry.text,
                every_minutes: (entry.every_ms / 60_000).max(1),
                window,
            }
        })
        .collect();
    let instances = crate::instances::list_instances(dirs, Some(current_id));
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
            gaze_mode: patch.gaze_mode,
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

    if !patch.add_reminders.is_empty() || !patch.remove_reminder_ids.is_empty() {
        let reminders_path = dirs.config_dir().join("reminders.json");
        let res = crate::reminders::update(&reminders_path, |entries| {
            if !patch.remove_reminder_ids.is_empty() {
                entries.retain(|e| !patch.remove_reminder_ids.iter().any(|id| id == &e.id));
            }
            for item in &patch.add_reminders {
                let text = crate::reminders::clean_text(&item.text);
                if text.is_empty() || !(5..=1440).contains(&item.every_minutes) {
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
                let id = crate::reminders::fresh_id(entries);
                entries.push(crate::reminders::ReminderEntry {
                    id,
                    text,
                    every_ms: item.every_minutes * 60_000,
                    from,
                    to,
                });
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};
    use whisker_platform::headless::HeadlessPlatform;
    use whisker_platform::settings::NewReminder;

    struct FakeAutostartPlatform {
        inner: HeadlessPlatform,
        autostart: AtomicBool,
    }

    impl FakeAutostartPlatform {
        fn new(initial: bool) -> Self {
            Self {
                inner: HeadlessPlatform,
                autostart: AtomicBool::new(initial),
            }
        }
    }

    impl Platform for FakeAutostartPlatform {
        fn name(&self) -> &'static str {
            self.inner.name()
        }
        fn session(&self) -> io::Result<whisker_platform::info::SessionInfo> {
            self.inner.session()
        }
        fn memory(&self) -> io::Result<whisker_platform::info::MemoryInfo> {
            self.inner.memory()
        }
        fn local_offset_secs(&self, unix: whisker_core::time::UnixMs) -> i32 {
            self.inner.local_offset_secs(unix)
        }
        fn monitors(&self) -> io::Result<Vec<whisker_platform::info::Monitor>> {
            self.inner.monitors()
        }
        fn cursor_pos(&self) -> io::Result<whisker_core::geom::Point> {
            self.inner.cursor_pos()
        }
        fn open_surface(
            &self,
            pos: whisker_core::geom::Point,
            size: whisker_core::geom::Point,
        ) -> io::Result<Box<dyn whisker_platform::surface::Surface>> {
            self.inner.open_surface(pos, size)
        }
        fn open_control(
            &self,
            id: &str,
        ) -> io::Result<Box<dyn whisker_platform::platform::ControlListener>> {
            self.inner.open_control(id)
        }
        fn control_request(&self, id: &str, line: &str) -> io::Result<String> {
            self.inner.control_request(id, line)
        }
        fn capture_region(
            &self,
            region: whisker_core::geom::Rect,
        ) -> io::Result<whisker_render::frame::Frame> {
            self.inner.capture_region(region)
        }
        fn left_button_down(&self) -> io::Result<bool> {
            self.inner.left_button_down()
        }
        fn foreground(&self) -> io::Result<Option<whisker_platform::info::ForegroundInfo>> {
            self.inner.foreground()
        }
        fn focused_is_password(&self) -> io::Result<bool> {
            self.inner.focused_is_password()
        }
        fn visible_windows(&self) -> io::Result<Vec<whisker_platform::info::RawWindow>> {
            self.inner.visible_windows()
        }
        fn last_input_ms(&self) -> io::Result<u64> {
            self.inner.last_input_ms()
        }
        fn boot_time(&self) -> io::Result<whisker_core::time::UnixMs> {
            self.inner.boot_time()
        }
        fn try_lock(
            &self,
            name: &str,
        ) -> io::Result<Option<Box<dyn whisker_platform::platform::NamedLock>>> {
            self.inner.try_lock(name)
        }
        fn autostart_status(&self) -> io::Result<bool> {
            Ok(self.autostart.load(Ordering::Relaxed))
        }
        fn set_autostart(&self, enabled: bool) -> io::Result<()> {
            self.autostart.store(enabled, Ordering::Relaxed);
            Ok(())
        }
    }

    fn temp_dirs(tag: &str) -> AppDirs {
        let dir =
            std::env::temp_dir().join(format!("voocat-settings-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let dirs = AppDirs { home: dir };
        dirs.ensure().unwrap();
        dirs
    }

    #[test]
    fn settings_round_trip_and_validation() {
        let dirs = temp_dirs("rt");
        let defaults = load(&dirs).unwrap();
        assert_eq!(defaults, AppSettings::default());
        assert_eq!(defaults.effective_volume(), 80);

        let updated = AppSettings {
            volume: 35,
            muted: true,
            wander: WanderFrequency::Off,
            window_terrain: false,
            do_not_disturb: true,
            gaze_mode: GazeMode::Cursor,
        };
        assert_eq!(updated.effective_volume(), 0);
        save(&dirs, &updated).unwrap();
        assert_eq!(load(&dirs).unwrap(), updated);

        // 旧版 settings.toml 缺少新字段时应兼容默认值。
        std::fs::write(path(&dirs), "volume = 50\nmuted = false\n").unwrap();
        let legacy = load(&dirs).unwrap();
        assert_eq!(legacy.wander, WanderFrequency::Rare);
        assert!(legacy.window_terrain);
        assert!(!legacy.do_not_disturb);
        assert_eq!(legacy.gaze_mode, GazeMode::Action);

        // 非法 wander / gaze_mode 值应报错。
        std::fs::write(path(&dirs), "wander = \"fast\"\n").unwrap();
        assert_eq!(load(&dirs).unwrap_err().kind(), io::ErrorKind::InvalidData);
        std::fs::write(path(&dirs), "gaze_mode = \"weird\"\n").unwrap();
        assert_eq!(load(&dirs).unwrap_err().kind(), io::ErrorKind::InvalidData);

        let bad = AppSettings {
            volume: 101,
            muted: false,
            wander: WanderFrequency::Normal,
            window_terrain: true,
            do_not_disturb: false,
            gaze_mode: GazeMode::Action,
        };
        assert_eq!(
            save(&dirs, &bad).unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
        let _ = std::fs::remove_dir_all(&dirs.home);
    }

    #[test]
    fn apply_patch_persists_llm_volume_autostart_and_reminders() {
        let dirs = temp_dirs("patch");
        let platform = FakeAutostartPlatform::new(false);
        // 预先关闭窗顶地形，验证设置面板保存其他字段时不会将其静默重置为 true。
        save(
            &dirs,
            &AppSettings {
                window_terrain: false,
                ..AppSettings::default()
            },
        )
        .unwrap();
        // 先写入一条旧提醒和一个旧密钥，验证保留原密钥与删旧增新。
        crate::llm_config::save(
            &dirs,
            &crate::llm_config::LlmConfig {
                enabled: Some(true),
                provider: "glm".into(),
                model: None,
                api_key: Some("sk-old-secret".into()),
                base_url: None,
            },
            false,
        )
        .unwrap();
        let rem_path = dirs.config_dir().join("reminders.json");
        crate::reminders::update(&rem_path, |entries| {
            entries.push(crate::reminders::ReminderEntry {
                id: "r1".into(),
                text: "旧提醒".into(),
                every_ms: 30 * 60_000,
                from: None,
                to: None,
            });
            Ok(())
        })
        .unwrap();

        let patch = SettingsPatch {
            llm_enabled: true,
            llm_provider: "deepseek".into(),
            llm_model: "deepseek-chat".into(),
            llm_base_url: "https://api.deepseek.com/v1".into(),
            llm_api_key: None,
            volume: 55,
            muted: false,
            autostart: true,
            wander: WanderFrequency::Off,
            do_not_disturb: true,
            gaze_mode: GazeMode::Cursor,
            add_reminders: vec![NewReminder {
                text: "喝口水".into(),
                every_minutes: 45,
                from: Some("09:00".into()),
                to: Some("18:00".into()),
            }],
            remove_reminder_ids: vec!["r1".into()],
            start_new_instance: false,
            stop_instance_ids: vec![],
        };
        let outcome = apply_patch(&dirs, &platform, &AppSettings::default(), &patch);
        assert!(outcome.warnings.is_empty(), "{:?}", outcome.warnings);
        assert!(outcome.llm_changed);
        assert!(outcome.reminders_changed);
        assert_eq!(
            load(&dirs).unwrap(),
            AppSettings {
                volume: 55,
                muted: false,
                wander: WanderFrequency::Off,
                window_terrain: false,
                do_not_disturb: true,
                gaze_mode: GazeMode::Cursor,
            }
        );
        assert!(platform.autostart_status().unwrap());

        let raw_llm = crate::llm_config::load_raw(&dirs).unwrap();
        assert_eq!(raw_llm.provider, "deepseek");
        assert_eq!(raw_llm.model.as_deref(), Some("deepseek-chat"));
        assert_eq!(raw_llm.api_key.as_deref(), Some("sk-old-secret"));

        let rems = crate::reminders::load(&rem_path).unwrap();
        assert_eq!(rems.len(), 1);
        assert_eq!(rems[0].text, "喝口水");
        assert_eq!(rems[0].every_ms, 45 * 60_000);
        assert_eq!(rems[0].from.as_deref(), Some("09:00"));

        let view = build_view(&dirs, &platform, &outcome.settings, "cat-1");
        assert!(view.llm_has_key);
        assert!(view.autostart);
        assert_eq!(view.volume, 55);
        assert_eq!(view.wander, WanderFrequency::Off);
        assert_eq!(view.reminders.len(), 1);
        assert_eq!(view.instances.len(), 1);
        // 磁盘 settings.toml 损坏时应隔离留证并沿用内存中的 current.window_terrain，而非重置为 true。
        std::fs::write(path(&dirs), "volume = not_a_toml_value").unwrap();
        let current = AppSettings {
            window_terrain: false,
            ..AppSettings::default()
        };
        let corrupt_out = apply_patch(&dirs, &platform, &current, &patch);
        assert!(!corrupt_out.warnings.is_empty());
        assert!(!corrupt_out.settings.window_terrain);
        assert!(!load(&dirs).unwrap().window_terrain);
        let has_quarantine = std::fs::read_dir(dirs.config_dir())
            .unwrap()
            .filter_map(Result::ok)
            .any(|e| e.file_name().to_string_lossy().contains("broken"));
        assert!(has_quarantine, "损坏的 settings.toml 应被隔离备份");

        let _ = std::fs::remove_dir_all(&dirs.home);
    }
}
