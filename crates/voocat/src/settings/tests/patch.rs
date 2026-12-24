//! `apply_patch` 全量字段持久化、数据目录切换与损坏配置隔离单元测试。

use super::*;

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
        pet_scale_pct: 125,
        pomodoro_focus_mins: 45,
        pomodoro_break_mins: 10,
        accessory: "none".into(),
        bubble_skin: "default".into(),
        moonlight_tint: false,
        ui_theme: "warm-paper".into(),
        weather_mode: WeatherModeSetting::Off,
        weather_manual: whisker_core::event::WeatherKind::Clear,
        weather_city: String::new(),
        ambient_sound: "off".into(),
        ambient_volume: 60,
        ambient_follow_pomodoro: false,
        show_debug_menu: false,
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
            pomodoro_focus_mins: 45,
            pomodoro_break_mins: 10,
            ui_theme: "warm-paper".into(),
            pet_scale_pct: 125,
            ..AppSettings::default()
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
    assert_eq!(view.pomodoro_focus_mins, 45);
    assert_eq!(view.pomodoro_break_mins, 10);
    assert_eq!(view.ui_theme, "warm-paper");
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
    keep_patch.ui_theme = "invalid-theme".into();
    keep_patch.pet_scale_pct = 999;
    let kept = apply_patch(&dirs, &platform, &AppSettings::default(), &keep_patch);
    assert_eq!(kept.settings.gaze_mode, GazeMode::Cursor);
    assert_eq!(load(&dirs).unwrap().gaze_mode, GazeMode::Cursor);
    assert_eq!(kept.settings.ui_theme, "system");
    assert_eq!(kept.settings.pet_scale_pct, 160);
    assert_eq!(load(&dirs).unwrap().pet_scale_pct, 160);

    let _ = std::fs::remove_dir_all(&dirs.home);
}
