//! 设置模块扩展单元测试：多模式提醒、阴影样式往返与按实例猫名读写。

use super::*;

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
        pet_scale_pct: 100,
        pomodoro_focus_mins: 25,
        pomodoro_break_mins: 5,
        accessory: "none".into(),
        bubble_skin: "default".into(),
        moonlight_tint: false,
        ui_theme: "system".into(),
        weather_mode: WeatherModeSetting::Off,
        weather_manual: whisker_core::event::WeatherKind::Clear,
        weather_city: String::new(),
        ambient_sound: "off".into(),
        ambient_volume: 60,
        ambient_follow_pomodoro: false,
        show_debug_menu: false,
        data_dir: None,
        add_reminders: vec![
            NewReminder {
                text: "一分钟喝水".into(),
                every_minutes: 1,
                from: None,
                to: None,
                weekdays: None,
            },
            whisker_platform::settings::new_daily_reminder("晨会".into(), "09:30".into()),
            whisker_platform::settings::new_once_reminder(
                "开会".into(),
                "14:00".into(),
                1_700_000_000_000,
            ),
        ],
        remove_reminder_ids: vec![],
        set_reminder_enabled: vec![],
        prune_done_reminders: false,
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

    // 1_700_000_000_000 为 2023-11-14 22:13:20 UTC；取同日早 1 小时以验证动态本地标签。
    let view = build_view_at(
        &dirs,
        &platform,
        &out.settings,
        "cat-1",
        ViewEnv {
            exe_dir: None,
            data_dir_overridden: false,
            data_dir_writable: true,
        },
        (1_700_000_000_000 - 3_600_000, 0),
    );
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
            "[单次 今天 22:13] 开会".to_string(),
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
