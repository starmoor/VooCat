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
    let empty_view = build_view_with_env(
        &dirs,
        &platform,
        &AppSettings::default(),
        "cat-1",
        None,
        false,
        true,
    );
    assert_eq!(empty_view.llm_provider, "deepseek");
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
        entries.push(crate::reminders::ReminderEntry::new_interval(
            "r1".into(),
            "旧提醒".into(),
            30 * 60_000,
            None,
            None,
        ));
        let mut keep = crate::reminders::ReminderEntry::new_interval(
            "r-keep".into(),
            "保留状态".into(),
            60 * 60_000,
            None,
            None,
        );
        keep.last_fired_ms = Some(1_700_000_000_000);
        keep.last_fired_day = Some("2026-12-18".into());
        keep.enabled = false;
        keep.weekdays = Some(vec![1, 3, 5]);
        keep.snooze_until_ms = Some(1_700_000_600_000);
        entries.push(keep);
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
            weekdays: None,
        }],
        remove_reminder_ids: vec!["r1".into()],
        set_reminder_enabled: vec![],
        prune_done_reminders: false,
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
    assert_eq!(rems.len(), 2);
    let kept = rems.iter().find(|r| r.id == "r-keep").unwrap();
    assert_eq!(kept.last_fired_ms, Some(1_700_000_000_000));
    assert_eq!(kept.last_fired_day.as_deref(), Some("2026-12-18"));
    assert!(!kept.enabled);
    assert_eq!(kept.weekdays, Some(vec![1, 3, 5]));
    assert_eq!(kept.snooze_until_ms, Some(1_700_000_600_000));
    let added = rems.iter().find(|r| r.text == "喝口水").unwrap();
    assert_eq!(added.every_ms, 45 * 60_000);
    assert_eq!(added.from.as_deref(), Some("09:00"));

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
    assert_eq!(view.reminders.len(), 2);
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
fn apply_patch_toggles_prunes_done_and_persists_weekdays() {
    let dirs = temp_dirs("r13b-rem");
    let platform = FakeAutostartPlatform::new(false);
    let rem_path = dirs.config_dir().join("reminders.json");
    let day = whisker_core::time::days_from_civil(2026, 12, 18) as u64;
    let ms = |d: u64, h: u64, m: u64| ((d * 86_400 + h * 3600 + m * 60) - 8 * 3600) * 1_000;
    let now = ms(day, 9, 0);

    crate::reminders::update(&rem_path, |entries| {
        let mut active = crate::reminders::ReminderEntry::new_daily(
            "r-on".into(),
            "晨会".into(),
            "09:30".into(),
        )
        .with_weekdays(Some(vec![1, 2, 3, 4, 5]));
        active.snooze_until_ms = Some(now + 300_000);
        entries.push(active);
        let mut paused = crate::reminders::ReminderEntry::new_interval(
            "r-off".into(),
            "歇会".into(),
            30 * 60_000,
            None,
            None,
        );
        paused.enabled = false;
        entries.push(paused);
        let mut keep = crate::reminders::ReminderEntry::new_interval(
            "r-stay".into(),
            "原样".into(),
            60 * 60_000,
            None,
            None,
        );
        keep.last_fired_ms = Some(now - 60_000);
        keep.last_fired_day = Some("2026-12-18".into());
        keep.snooze_until_ms = Some(now + 600_000);
        keep.done_at_ms = Some(now - 10_000);
        entries.push(keep);
        entries.push(crate::reminders::ReminderEntry::new_once(
            "r-done".into(),
            "旧单次".into(),
            ms(day, 8, 0),
            "08:00".into(),
            true,
        ));
        entries.push(crate::reminders::ReminderEntry::new_once(
            "r-todo".into(),
            "新单次".into(),
            ms(day + 1, 14, 0),
            "旧".into(),
            false,
        ));
        Ok(())
    })
    .unwrap();

    let base_patch = SettingsPatch {
        llm_enabled: false,
        llm_provider: "deepseek".into(),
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
        add_reminders: vec![],
        remove_reminder_ids: vec![],
        set_reminder_enabled: vec![("r-on".into(), false), ("r-off".into(), true)],
        prune_done_reminders: true,
        start_new_instance: false,
        stop_instance_ids: vec![],
    };
    // 即使增删为空，仅启停/清理也应触发 reminders_changed 并落盘。
    let out = apply_patch(&dirs, &platform, &AppSettings::default(), &base_patch);
    assert!(out.warnings.is_empty(), "{:?}", out.warnings);
    assert!(out.reminders_changed);
    // 重复应用保持幂等。
    let out2 = apply_patch(&dirs, &platform, &AppSettings::default(), &base_patch);
    assert!(out2.reminders_changed);

    let mut add_patch = base_patch.clone();
    add_patch.set_reminder_enabled.clear();
    add_patch.prune_done_reminders = false;
    add_patch.add_reminders = vec![
        whisker_platform::settings::new_daily_reminder("周会".into(), "10:00".into())
            .with_weekdays(Some(vec![5, 1, 3, 1, 9])),
    ];
    let out3 = apply_patch(&dirs, &platform, &AppSettings::default(), &add_patch);
    assert!(out3.warnings.is_empty(), "{:?}", out3.warnings);

    let saved = crate::reminders::load(&rem_path).unwrap();
    assert!(!saved.iter().any(|r| r.id == "r-done"));
    let r_on = saved.iter().find(|r| r.id == "r-on").unwrap();
    assert!(!r_on.enabled);
    assert_eq!(r_on.weekdays, Some(vec![1, 2, 3, 4, 5]));
    assert_eq!(r_on.snooze_until_ms, Some(now + 300_000));
    assert!(saved.iter().find(|r| r.id == "r-off").unwrap().enabled);
    let r_stay = saved.iter().find(|r| r.id == "r-stay").unwrap();
    assert_eq!(r_stay.last_fired_ms, Some(now - 60_000));
    assert_eq!(r_stay.last_fired_day.as_deref(), Some("2026-12-18"));
    assert_eq!(r_stay.snooze_until_ms, Some(now + 600_000));
    assert_eq!(r_stay.done_at_ms, Some(now - 10_000));
    let weekly = saved.iter().find(|r| r.text == "周会").unwrap();
    assert_eq!(weekly.weekdays, Some(vec![1, 3, 5]));

    let view = build_view_at(
        &dirs,
        &platform,
        &out3.settings,
        "cat-1",
        ViewEnv {
            exe_dir: None,
            data_dir_overridden: false,
            data_dir_writable: true,
        },
        (now, 8 * 3600),
    );
    let todo = view.reminders.iter().find(|r| r.id == "r-todo").unwrap();
    assert_eq!(todo.window.as_deref(), Some("once:明天 14:00"));
    assert!(!todo.done && todo.enabled);
    let v_on = view.reminders.iter().find(|r| r.id == "r-on").unwrap();
    assert!(!v_on.enabled);
    assert_eq!(v_on.weekdays, Some(vec![1, 2, 3, 4, 5]));

    let _ = std::fs::remove_dir_all(&dirs.home);
}

mod extras;
mod mods;
