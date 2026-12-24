//! R112 极简右键菜单收敛（<= 12 项）、开发者调试入口开关、番茄钟阶段展示与新设置字段落盘回环测试。

use super::*;

#[test]
fn hides_care_actions_and_reflects_minimal_daily_menu() {
    use whisker_core::pomodoro::Pomodoro;

    let mut settings = crate::settings::AppSettings::default();
    let idle = Pomodoro::default().status(MonoMs(0));
    let default_items =
        menu::build_context_menu(&settings, &idle, menu::CompanionMenuState::default());

    let actionable: Vec<(&str, menu::ContextAction)> = default_items
        .iter()
        .filter_map(|(text, act)| act.map(|a| (text.as_str(), a)))
        .collect();
    assert_eq!(actionable.len(), 15, "默认二级右键菜单应含 15 项可操作入口");
    assert_eq!(
        actionable,
        vec![
            ("聊一句…", menu::ContextAction::QuickChat),
            ("猫咪状态…", menu::ContextAction::CatAttributes),
            ("互动与投喂\t喂小鱼干", menu::ContextAction::FeedFish),
            ("互动与投喂\t喂猫条", menu::ContextAction::FeedTube),
            ("互动与投喂\t一起喝口水", menu::ContextAction::DrinkTogether),
            ("互动与投喂\t追逐游戏", menu::ContextAction::ToggleLaser),
            ("互动与投喂\t丢毛线球", menu::ContextAction::ToggleYarnBall),
            (
                "专注与效率\t开始番茄钟（25/5）",
                menu::ContextAction::PomodoroStart,
            ),
            (
                "专注与效率\t迷你计时浮窗",
                menu::ContextAction::TogglePomodoroMini,
            ),
            ("专注与效率\t今日便签…", menu::ContextAction::StickyNotes),
            ("专注与效率\t今日回顾", menu::ContextAction::DailyReview),
            ("免打扰（固定空白区）", menu::ContextAction::ToggleDnd),
            ("我的猫咪…", menu::ContextAction::PetProfile),
            (
                "设置…",
                menu::ContextAction::Core(whisker_core::world::MENU_SETTINGS),
            ),
            (
                "退出 VooCat",
                menu::ContextAction::Core(whisker_core::world::MENU_QUIT),
            ),
        ]
    );
    assert_eq!(
        default_items[2],
        ("-".to_string(), None),
        "核心对话与即时状态应独立位于第一层，通过分隔线与二级分组区分"
    );

    for excluded in [
        "摸摸头",
        "喂食",
        "喂水",
        "玩一会儿",
        "给零食",
        "逗猫激光红点",
        "激光",
        "眼神配合动作",
        "窗顶地形",
        "拍一张贴纸",
        "专注呼吸放松",
        "钻纸箱",
        "气泡皮肤",
        "小配饰",
        "桌面微天气",
        "散步频率",
        "向左走",
        "向右走",
        "跳上窗顶",
        "重看开箱",
        "调试面板…",
    ] {
        assert!(
            default_items
                .iter()
                .all(|(text, _)| !text.contains(excluded)),
            "右键主菜单不应包含已迁出、改名或隐藏项：{excluded}"
        );
    }

    settings.do_not_disturb = true;
    let dnd_items = menu::build_context_menu(
        &settings,
        &idle,
        menu::CompanionMenuState {
            laser_active: true,
            yarn_active: true,
            nest_placed: true,
        },
    );
    assert!(dnd_items.iter().any(
        |(t, a)| t == "[x] 免打扰（固定空白区）" && *a == Some(menu::ContextAction::ToggleDnd)
    ));
    assert!(dnd_items.iter().any(|(t, a)| {
        t == "互动与投喂\t[x] 追逐游戏" && *a == Some(menu::ContextAction::ToggleLaser)
    }));
    assert!(dnd_items.iter().any(|(t, a)| {
        t == "互动与投喂\t[x] 丢毛线球" && *a == Some(menu::ContextAction::ToggleYarnBall)
    }));
    assert!(dnd_items.iter().any(|(t, a)| {
        t == "互动与投喂\t收回猫窝" && *a == Some(menu::ContextAction::ToggleNest)
    }));
}

#[test]
fn debug_panel_entry_follows_show_debug_menu_setting() {
    use whisker_core::{pomodoro::Pomodoro, world::MENU_DEBUG};

    let idle = Pomodoro::default().status(MonoMs(0));
    let mut settings = crate::settings::AppSettings::default();
    assert!(!settings.show_debug_menu);
    let default_items =
        menu::build_context_menu(&settings, &idle, menu::CompanionMenuState::default());
    assert!(
        default_items.iter().all(|(label, _)| label != "调试面板…"),
        "默认关闭 show_debug_menu 时不应展示调试面板入口"
    );

    settings.show_debug_menu = true;
    let dev_items = menu::build_context_menu(&settings, &idle, menu::CompanionMenuState::default());
    let debug_idx = dev_items
        .iter()
        .position(|(label, act)| {
            label == "调试面板…" && *act == Some(menu::ContextAction::Core(MENU_DEBUG))
        })
        .expect("开启 show_debug_menu 后应出现调试面板入口");
    let settings_idx = dev_items
        .iter()
        .position(|(label, _)| label == "设置…")
        .expect("右键菜单应包含设置入口");
    assert_eq!(debug_idx + 1, settings_idx);
}

#[test]
fn pomodoro_menu_tracks_custom_durations_and_active_phases() {
    use whisker_core::pomodoro::{Pomodoro, PomodoroConfig};

    let settings = crate::settings::AppSettings {
        pomodoro_focus_mins: 45,
        pomodoro_break_mins: 10,
        ..crate::settings::AppSettings::default()
    };
    let mut pomo = Pomodoro::default();
    let idle_items = menu::build_context_menu(
        &settings,
        &pomo.status(MonoMs(0)),
        menu::CompanionMenuState::default(),
    );
    assert!(
        idle_items
            .iter()
            .any(|(t, _)| t == "专注与效率\t开始番茄钟（45/10）")
    );

    pomo.start(PomodoroConfig::new(25, 5), MonoMs(0));
    let focus_items = menu::build_context_menu(
        &settings,
        &pomo.status(MonoMs(48_000)),
        menu::CompanionMenuState::default(),
    );
    assert!(
        focus_items
            .iter()
            .any(|(t, a)| t == "专注与效率\t!番茄钟：专注中 24:12" && a.is_none())
    );
    assert!(
        focus_items
            .iter()
            .any(|(_, a)| *a == Some(menu::ContextAction::PomodoroPause))
    );
    assert!(
        focus_items
            .iter()
            .any(|(_, a)| *a == Some(menu::ContextAction::PomodoroSkip))
    );
    assert!(
        focus_items
            .iter()
            .any(|(_, a)| *a == Some(menu::ContextAction::PomodoroStop))
    );

    assert!(pomo.pause(MonoMs(48_000)));
    let paused_items = menu::build_context_menu(
        &settings,
        &pomo.status(MonoMs(90_000)),
        menu::CompanionMenuState::default(),
    );
    assert!(
        paused_items
            .iter()
            .any(|(t, _)| t == "专注与效率\t!番茄钟：已暂停 24:12")
    );
    assert!(
        paused_items
            .iter()
            .any(|(_, a)| *a == Some(menu::ContextAction::PomodoroResume))
    );

    assert!(pomo.skip(MonoMs(90_000)).is_some());
    let break_items = menu::build_context_menu(
        &settings,
        &pomo.status(MonoMs(100_000)),
        menu::CompanionMenuState::default(),
    );
    assert!(
        break_items
            .iter()
            .any(|(t, _)| t == "专注与效率\t!番茄钟：休息中 04:50")
    );
}

#[test]
fn settings_dialog_round_trips_r112_appearance_weather_ambient_and_debug_menu() {
    let _guard = SETTINGS_SESSION_TEST_LOCK.lock().unwrap();
    let dir = std::env::temp_dir().join(format!("voocat-r112-settings-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let dirs = AppDirs { home: dir.clone() };
    dirs.ensure().unwrap();

    let patch = whisker_platform::settings::SettingsPatch {
        llm_enabled: false,
        llm_provider: "glm".into(),
        llm_model: String::new(),
        llm_base_url: String::new(),
        llm_api_key: None,
        volume: 75,
        muted: false,
        autostart: false,
        wander: whisker_core::behavior::WanderFrequency::Normal,
        do_not_disturb: false,
        gaze_mode: whisker_core::gaze::GazeMode::Action,
        shadow_style: whisker_platform::settings::ShadowStyleSetting::NeutralHalo,
        pet_scale_pct: 100,
        pomodoro_focus_mins: 30,
        pomodoro_break_mins: 5,
        accessory: "bowtie".into(),
        bubble_skin: "starlight".into(),
        moonlight_tint: true,
        ui_theme: "system".into(),
        weather_mode: whisker_platform::settings::WeatherModeSetting::Manual,
        weather_manual: whisker_core::event::WeatherKind::Rain,
        weather_city: "  Shanghai  ".into(),
        ambient_sound: "rain".into(),
        ambient_volume: 85,
        ambient_follow_pomodoro: true,
        show_debug_menu: true,
        data_dir: None,
        add_reminders: vec![],
        remove_reminder_ids: vec![],
        set_reminder_enabled: vec![],
        prune_done_reminders: false,
        start_new_instance: false,
        stop_instance_ids: vec![],
    };
    let platform = Arc::new(MockSettingsPlatform {
        autostart: AtomicBool::new(false),
        focus_calls: std::sync::atomic::AtomicUsize::new(0),
        patch: std::sync::Mutex::new(Some(patch)),
    });
    let (mut app, rx, _script) = app_with_window(vec![UiEvent::OpenSettings]);
    app.dirs = dirs.clone();
    app.reminders_path = dirs.config_dir().join("reminders.json");
    app.platform = platform;
    let mut tick = None;
    app.step(&rx, &mut tick).unwrap();

    assert_eq!(app.settings.accessory, "bowtie");
    assert_eq!(
        app.look.accessories,
        whisker_render::AccessorySet::from_single(whisker_render::AccessoryKind::Bowtie)
    );
    assert_eq!(app.settings.bubble_skin, "starlight");
    assert!(app.settings.moonlight_tint);
    assert_eq!(
        app.settings.weather_mode,
        whisker_platform::settings::WeatherModeSetting::Manual
    );
    assert_eq!(
        app.settings.weather_manual,
        whisker_core::event::WeatherKind::Rain
    );
    assert_eq!(app.settings.weather_city, "Shanghai");
    assert_eq!(
        app.world.weather_kind(),
        whisker_core::event::WeatherKind::Rain
    );
    assert_eq!(
        app.settings.ambient_sound,
        crate::settings::AmbientSoundSetting::Rain
    );
    assert_eq!(app.settings.ambient_volume, 85);
    assert!(app.settings.ambient_follow_pomodoro);
    assert!(app.settings.show_debug_menu);

    let reloaded = crate::settings::load(&dirs).unwrap();
    assert_eq!(reloaded.accessory, "bowtie");
    assert_eq!(reloaded.bubble_skin, "starlight");
    assert!(reloaded.moonlight_tint);
    assert_eq!(
        reloaded.weather_mode,
        whisker_platform::settings::WeatherModeSetting::Manual
    );
    assert_eq!(
        reloaded.weather_manual,
        whisker_core::event::WeatherKind::Rain
    );
    assert_eq!(reloaded.weather_city, "Shanghai");
    assert!(reloaded.show_debug_menu);

    app.reset_weather_sync_for_test();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn weather_sync_offline_mock_drives_world_and_degrades_silently() {
    use std::time::{Duration, Instant};
    use whisker_core::event::WeatherKind;
    use whisker_platform::settings::WeatherModeSetting;

    let _guard = SETTINGS_SESSION_TEST_LOCK.lock().unwrap();
    let (mut app, _rx, _script) = app_with_window(vec![]);
    app.id = format!("r113-weather-mock-{}", std::process::id());
    app.reset_weather_sync_for_test();

    // 1. LiveSync 但未设城市：不触发请求，摘要提示未设城市。
    app.settings.weather_mode = WeatherModeSetting::LiveSync;
    app.settings.weather_city.clear();
    let t0 = Instant::now();
    assert!(!app.trigger_weather_sync_with(t0, |_| unreachable!()));
    assert_eq!(
        app.build_debug_snapshot(MonoMs(0)).weather_sync_summary,
        "实时同步(未设城市)"
    );

    // 2. 设城市后用离线 mock 拉取 Rain：非阻塞线程解析 JSON 并驱动 Event::Weather(Rain) 与调试摘要。
    app.settings.weather_city = "Shanghai".into();
    assert!(app.trigger_weather_sync_with(t0, |url| {
        if url.contains("geocoding") {
            Some(
                r#"{"results":[{"name":"上海","latitude":31.2304,"longitude":121.4737}]}"#
                    .to_string(),
            )
        } else {
            Some(
                r#"{"current":{"temperature_2m":21.4,"is_day":1,"weather_code":61,"wind_speed_10m":12.0}}"#
                    .to_string(),
            )
        }
    }));
    let mut got = None;
    for _ in 0..80 {
        if let Some(snap) = app.drain_weather_sync_result() {
            got = Some(snap);
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(got.is_some(), "离线 mock 同步应在短时间内返回结果");
    assert_eq!(app.world.weather_kind(), WeatherKind::Rain);
    let debug_snap = app.build_debug_snapshot(MonoMs(10));
    assert_eq!(debug_snap.weather_sync_summary, "上海 细雨 21℃");

    // 3. 冷却期内同城不重复触发。
    assert!(!app.trigger_weather_sync_with(t0 + Duration::from_secs(60), |_| unreachable!()));

    // 4. 模拟更换城市：重置同步器后立刻允许新一轮拉取；若返回 None（网络/解析异常）静默降级不改既有天气。
    let prev_city = app.settings.weather_city.clone();
    app.settings.weather_city = "Beijing".into();
    app.on_weather_settings_changed(WeatherModeSetting::LiveSync, WeatherKind::Clear, &prev_city);
    assert!(app.trigger_weather_sync_with(t0 + Duration::from_secs(61), |_| None));
    std::thread::sleep(Duration::from_millis(30));
    assert!(app.drain_weather_sync_result().is_none());
    assert_eq!(app.world.weather_kind(), WeatherKind::Rain);

    // 5. 切回 Off 立刻清回 Clear。
    app.settings.weather_mode = WeatherModeSetting::Off;
    app.on_weather_settings_changed(WeatherModeSetting::LiveSync, WeatherKind::Clear, "Beijing");
    assert_eq!(app.world.weather_kind(), WeatherKind::Clear);
    assert_eq!(
        app.build_debug_snapshot(MonoMs(20)).weather_sync_summary,
        "关闭"
    );
    app.reset_weather_sync_for_test();
}

#[test]
fn debug_snapshot_exposes_world_engagement_snapshot_and_stationary_lock() {
    let (mut app, _rx, _script) = app_with_window(vec![]);
    app.id = format!("r113-engagement-{}", std::process::id());
    let now = MonoMs(100);
    let expected = app.world.engagement_snapshot();
    let snap = app.build_debug_snapshot(now);

    assert!((snap.engagement_willingness - expected.engagement_willingness).abs() < 1e-6);
    assert!((snap.playfulness - expected.playfulness).abs() < 1e-6);
    assert!((snap.mood_score - expected.mood_score).abs() < 1e-6);
    assert!((snap.lively_norm - expected.lively_norm).abs() < 1e-6);
    assert!((snap.curious_norm - expected.curious_norm).abs() < 1e-6);
    assert!((snap.affectionate_norm - expected.affectionate_norm).abs() < 1e-6);
    assert_eq!(
        snap.hand_play_reaction,
        expected.hand_play_reaction.as_str()
    );
    assert_eq!(snap.hand_play_active, expected.hand_play_active);
    assert_eq!(snap.stationary_lock, expected.stationary_lock);

    // 触发钻纸箱进入定身态，确认 stationary_lock 反映到 DebugSnapshot。
    app.world.note_mono(MonoMs(200));
    let _ = app.feed(vec![whisker_core::event::Event::PeekBox(
        whisker_core::event::PeekBoxCommand::Start,
    )]);
    let locked_expected = app.world.engagement_snapshot();
    let locked_snap = app.build_debug_snapshot(MonoMs(250));
    assert!(locked_expected.stationary_lock);
    assert!(locked_snap.stationary_lock);
    assert_eq!(locked_snap.stationary_lock, locked_expected.stationary_lock);
}
