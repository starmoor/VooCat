//! R112 极简右键菜单收敛（<= 12 项）、开发者调试入口开关、番茄钟阶段展示与新设置字段落盘回环测试。

use super::*;

#[test]
fn hides_care_actions_and_reflects_minimal_daily_menu() {
    use whisker_core::pomodoro::Pomodoro;

    let mut settings = crate::settings::AppSettings::default();
    let idle = Pomodoro::default().status(MonoMs(0));
    let default_items = menu::build_context_menu(&settings, &idle, menu::CompanionMenuState);
    assert!(
        default_items.len() <= 12,
        "默认极简右键主菜单总条目应 <= 12（当前 {}）：{default_items:?}",
        default_items.len()
    );

    let actionable: Vec<(&str, menu::ContextAction)> = default_items
        .iter()
        .filter_map(|(text, act)| act.map(|a| (text.as_str(), a)))
        .collect();
    assert_eq!(actionable.len(), 9, "默认右键主菜单应仅含 9 项高频日常操作");
    assert_eq!(
        actionable,
        vec![
            ("喂小鱼干", menu::ContextAction::FeedFish),
            ("喂猫条", menu::ContextAction::FeedTube),
            ("聊一句…", menu::ContextAction::QuickChat),
            ("开始番茄钟（25/5）", menu::ContextAction::PomodoroStart),
            ("今日便签…", menu::ContextAction::StickyNotes),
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

    for excluded in [
        "摸摸头",
        "喂食",
        "喂水",
        "玩一会儿",
        "给零食",
        "眼神配合动作",
        "窗顶地形",
        "拍一张贴纸",
        "专注呼吸放松",
        "逗猫模式",
        "钻纸箱",
        "毛线球",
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
            "极简主菜单不应包含已迁出或隐藏项：{excluded}"
        );
    }

    settings.do_not_disturb = true;
    let dnd_items = menu::build_context_menu(&settings, &idle, menu::CompanionMenuState);
    assert!(dnd_items.iter().any(
        |(t, a)| t == "[x] 免打扰（固定空白区）" && *a == Some(menu::ContextAction::ToggleDnd)
    ));
}

#[test]
fn debug_panel_entry_follows_show_debug_menu_setting() {
    use whisker_core::{pomodoro::Pomodoro, world::MENU_DEBUG};

    let idle = Pomodoro::default().status(MonoMs(0));
    let mut settings = crate::settings::AppSettings::default();
    assert!(!settings.show_debug_menu);
    let default_items = menu::build_context_menu(&settings, &idle, menu::CompanionMenuState);
    assert!(
        default_items.iter().all(|(label, _)| label != "调试面板…"),
        "默认关闭 show_debug_menu 时不应展示调试面板入口"
    );

    settings.show_debug_menu = true;
    let dev_items = menu::build_context_menu(&settings, &idle, menu::CompanionMenuState);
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
    let idle_items =
        menu::build_context_menu(&settings, &pomo.status(MonoMs(0)), menu::CompanionMenuState);
    assert!(idle_items.iter().any(|(t, _)| t == "开始番茄钟（45/10）"));

    pomo.start(PomodoroConfig::new(25, 5), MonoMs(0));
    let focus_items = menu::build_context_menu(
        &settings,
        &pomo.status(MonoMs(48_000)),
        menu::CompanionMenuState,
    );
    assert!(
        focus_items
            .iter()
            .any(|(t, a)| t == "番茄钟：专注中 24:12" && a.is_none())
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
        menu::CompanionMenuState,
    );
    assert!(
        paused_items
            .iter()
            .any(|(t, _)| t == "番茄钟：已暂停 24:12")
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
        menu::CompanionMenuState,
    );
    assert!(break_items.iter().any(|(t, _)| t == "番茄钟：休息中 04:50"));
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
        pomodoro_focus_mins: 30,
        pomodoro_break_mins: 5,
        accessory: "bowtie".into(),
        bubble_skin: "starlight".into(),
        moonlight_tint: true,
        weather_mode: whisker_platform::settings::WeatherModeSetting::Manual,
        weather_manual: whisker_core::event::WeatherKind::Rain,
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
    assert_eq!(app.look.accessory, whisker_render::AccessoryKind::Bowtie);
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
    assert!(reloaded.show_debug_menu);

    let _ = std::fs::remove_dir_all(&dir);
}
