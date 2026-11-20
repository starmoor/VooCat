//! 应用设置持久化、默认值回退、损坏隔离与 `apply_patch` 字段保留单元测试。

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
    let dir = std::env::temp_dir().join(format!("voocat-settings-{tag}-{}", std::process::id()));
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
        shadow_style: ShadowStyleSetting::NeutralHalo,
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
        shadow_style: ShadowStyleSetting::Dark,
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
        shadow_style: ShadowStyleSetting::NeutralHalo,
        data_dir: None,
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
    assert!(!outcome.data_dir_saved);
    // 设置面板已移除眼神调试开关，patch.gaze_mode 不应覆盖磁盘/既有值。
    assert_eq!(
        load(&dirs).unwrap(),
        AppSettings {
            volume: 55,
            muted: false,
            wander: WanderFrequency::Off,
            window_terrain: false,
            do_not_disturb: true,
            gaze_mode: GazeMode::Action,
            shadow_style: ShadowStyleSetting::NeutralHalo,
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

    let exe_dir = dirs.home.join("exe");
    std::fs::create_dir_all(&exe_dir).unwrap();
    let view = build_view_with_env(
        &dirs,
        &platform,
        &outcome.settings,
        "cat-1",
        Some(&exe_dir),
        false,
        true,
    );
    assert!(view.llm_has_key);
    assert!(view.autostart);
    assert_eq!(view.volume, 55);
    assert_eq!(view.wander, WanderFrequency::Off);
    assert_eq!(view.data_dir, dirs.home.to_string_lossy());
    assert!(!view.data_dir_overridden);
    assert!(view.data_dir_writable);
    assert_eq!(view.pending_data_dir, None);
    assert_eq!(view.reminders.len(), 1);
    assert_eq!(view.instances.len(), 1);

    // 切换数据目录仅更新指针文件，并在重启前通过 pending_data_dir 反映；环境变量覆盖时拒绝写入。
    let next_data = dirs.home.join("next-data");
    let mut dir_patch = patch.clone();
    dir_patch.add_reminders.clear();
    dir_patch.remove_reminder_ids.clear();
    dir_patch.data_dir = Some(next_data.to_string_lossy().into_owned());
    let env_out = apply_patch_with_env(
        &dirs,
        &platform,
        &outcome.settings,
        &dir_patch,
        Some(&exe_dir),
        true,
    );
    assert!(!env_out.warnings.is_empty());
    assert!(!env_out.data_dir_saved);
    assert!(!AppDirs::pointer_file_path(&exe_dir).exists());

    let dir_out = apply_patch_with_env(
        &dirs,
        &platform,
        &outcome.settings,
        &dir_patch,
        Some(&exe_dir),
        false,
    );
    assert!(dir_out.warnings.is_empty(), "{:?}", dir_out.warnings);
    assert!(dir_out.data_dir_saved);
    let view_after = build_view_with_env(
        &dirs,
        &platform,
        &outcome.settings,
        "cat-1",
        Some(&exe_dir),
        false,
        true,
    );
    assert_eq!(
        view_after.pending_data_dir.as_deref(),
        Some(next_data.to_string_lossy().as_ref())
    );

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

    // 磁盘为 Cursor 时，即使 patch 传 Action 也不得被覆写。
    save(
        &dirs,
        &AppSettings {
            gaze_mode: GazeMode::Cursor,
            ..AppSettings::default()
        },
    )
    .unwrap();
    let mut keep_patch = patch.clone();
    keep_patch.gaze_mode = GazeMode::Action;
    let kept = apply_patch(&dirs, &platform, &AppSettings::default(), &keep_patch);
    assert_eq!(kept.settings.gaze_mode, GazeMode::Cursor);
    assert_eq!(load(&dirs).unwrap().gaze_mode, GazeMode::Cursor);

    let _ = std::fs::remove_dir_all(&dirs.home);
}

#[test]
fn apply_patch_supports_1min_daily_and_once_reminders() {
    let dirs = temp_dirs("multi-rem");
    let platform = FakeAutostartPlatform::new(false);
    let patch = SettingsPatch {
        llm_enabled: false,
        llm_provider: "glm".into(),
        llm_model: String::new(),
        llm_base_url: String::new(),
        llm_api_key: None,
        volume: 80,
        muted: false,
        autostart: false,
        wander: WanderFrequency::Rare,
        do_not_disturb: false,
        gaze_mode: GazeMode::Action,
        shadow_style: ShadowStyleSetting::Dark,
        data_dir: None,
        add_reminders: vec![
            NewReminder {
                text: "一分钟喝水".into(),
                every_minutes: 1,
                from: None,
                to: None,
            },
            whisker_platform::settings::new_daily_reminder("晨会".into(), "09:30".into()),
            whisker_platform::settings::new_once_reminder(
                "开会".into(),
                "14:00".into(),
                1_700_000_000_000,
            ),
        ],
        remove_reminder_ids: vec![],
        start_new_instance: false,
        stop_instance_ids: vec![],
    };
    let out = apply_patch(&dirs, &platform, &AppSettings::default(), &patch);
    assert!(out.warnings.is_empty(), "{:?}", out.warnings);
    assert!(out.reminders_changed);

    let rem_path = dirs.config_dir().join("reminders.json");
    let saved = crate::reminders::load(&rem_path).unwrap();
    assert_eq!(saved.len(), 3);
    assert_eq!(saved[0].every_ms, 60_000);
    assert_eq!(saved[1].from.as_deref(), Some("daily:09:30"));
    assert_eq!(saved[2].every_ms, 1_700_000_000_000);
    assert_eq!(saved[2].from.as_deref(), Some("once:14:00"));

    let view = build_view_with_env(&dirs, &platform, &out.settings, "cat-1", None, false, true);
    let rows: Vec<String> = view
        .reminders
        .iter()
        .map(whisker_platform::settings::format_reminder_view_row)
        .collect();
    assert_eq!(
        rows,
        vec![
            "[每1分] 一分钟喝水".to_string(),
            "[每天 09:30] 晨会".to_string(),
            "[单次 14:00] 开会".to_string(),
        ]
    );
    let _ = std::fs::remove_dir_all(&dirs.home);
}

#[test]
fn shadow_style_defaults_roundtrips_and_rejects_invalid() {
    let dirs = temp_dirs("shadow-style");
    let platform = FakeAutostartPlatform::new(false);
    dirs.ensure().unwrap();
    let cfg_path = path(&dirs);

    // 旧配置缺省 shadow_style 应回退 Dark，确保既有快照零 diff。
    std::fs::write(&cfg_path, "volume = 65\nmuted = false\nwander = \"rare\"\n").unwrap();
    let legacy = load(&dirs).unwrap();
    assert_eq!(legacy.shadow_style, ShadowStyleSetting::Dark);
    assert_eq!(
        shadow_style_to_render(legacy.shadow_style),
        whisker_render::scene::ShadowStyle::Dark
    );

    // neutral_halo 往返读写与 view/patch 透传。
    let mut updated = legacy.clone();
    updated.shadow_style = ShadowStyleSetting::NeutralHalo;
    save(&dirs, &updated).unwrap();
    let loaded = load(&dirs).unwrap();
    assert_eq!(loaded.shadow_style, ShadowStyleSetting::NeutralHalo);
    assert_eq!(
        shadow_style_to_render(loaded.shadow_style),
        whisker_render::scene::ShadowStyle::NeutralHalo
    );
    let view = build_view_with_env(&dirs, &platform, &loaded, "cat-1", None, false, true);
    assert_eq!(view.shadow_style, ShadowStyleSetting::NeutralHalo);

    // 非法 shadow_style 应返回 InvalidData。
    std::fs::write(&cfg_path, "shadow_style = \"neon\"\n").unwrap();
    let err = load(&dirs).unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::InvalidData);
    assert!(err.to_string().contains("shadow_style"));

    let _ = std::fs::remove_dir_all(&dirs.home);
}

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
