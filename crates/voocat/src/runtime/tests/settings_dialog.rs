//! 运行时托盘退出、设置弹窗应用补丁、改猫名删实例与开箱铭牌聚焦测试。
//! 子模块导航：改猫名删实例与拉取回调 `instance_and_fetcher`；激光/躲猫猫菜单与长期记忆卡 `companion_menu`；小猫窝、踩踩屏幕菜单与伴随白噪音运行期同步 `nest_and_ambient`；小配饰切换、步数展示与喝水歇眼闹钟 `r105_companion`；喝水打卡、气泡皮肤与月光柔化开关 `r107_drink_todo`；复位猫窝/水碗位置菜单 `r108_reset_props`；每日心情打卡与周报心情微栏 `r109_daily_mood`；呼吸引导与小花盆菜单 `r110_breathing_plant`。

use whisker_platform::{headless::HeadlessPlatform, surface::UiEvent};

use super::*;

mod companion_menu;
mod instance_and_fetcher;
mod nest_and_ambient;
mod r105_companion;
mod r107_drink_todo;
mod r108_reset_props;
mod r109_daily_mood;
mod r110_breathing_plant;

/// 串行化访问全局设置面板会话状态（`SESSION_EXTRAS` / `MODEL_FETCHER`）的测试。
pub(super) static SETTINGS_SESSION_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

struct MockSettingsPlatform {
    autostart: AtomicBool,
    focus_calls: std::sync::atomic::AtomicUsize,
    patch: std::sync::Mutex<Option<whisker_platform::settings::SettingsPatch>>,
}

impl Platform for MockSettingsPlatform {
    fn name(&self) -> &'static str {
        "mock-settings"
    }
    fn monitors(&self) -> io::Result<Vec<Monitor>> {
        HeadlessPlatform.monitors()
    }
    fn cursor_pos(&self) -> io::Result<Point> {
        HeadlessPlatform.cursor_pos()
    }
    fn session(&self) -> io::Result<whisker_platform::info::SessionInfo> {
        HeadlessPlatform.session()
    }
    fn memory(&self) -> io::Result<whisker_platform::info::MemoryInfo> {
        HeadlessPlatform.memory()
    }
    fn open_surface(&self, pos: Point, size: Point) -> io::Result<Box<dyn Surface>> {
        HeadlessPlatform.open_surface(pos, size)
    }
    fn open_control(
        &self,
        id: &str,
    ) -> io::Result<Box<dyn whisker_platform::platform::ControlListener>> {
        HeadlessPlatform.open_control(id)
    }
    fn control_request(&self, id: &str, line: &str) -> io::Result<String> {
        HeadlessPlatform.control_request(id, line)
    }
    fn local_offset_secs(&self, unix: whisker_core::time::UnixMs) -> i32 {
        HeadlessPlatform.local_offset_secs(unix)
    }
    fn capture_region(&self, region: Rect) -> io::Result<Frame> {
        HeadlessPlatform.capture_region(region)
    }
    fn left_button_down(&self) -> io::Result<bool> {
        HeadlessPlatform.left_button_down()
    }
    fn foreground(&self) -> io::Result<Option<whisker_platform::info::ForegroundInfo>> {
        HeadlessPlatform.foreground()
    }
    fn focused_is_password(&self) -> io::Result<bool> {
        HeadlessPlatform.focused_is_password()
    }
    fn visible_windows(&self) -> io::Result<Vec<whisker_platform::info::RawWindow>> {
        HeadlessPlatform.visible_windows()
    }
    fn last_input_ms(&self) -> io::Result<u64> {
        HeadlessPlatform.last_input_ms()
    }
    fn boot_time(&self) -> io::Result<whisker_core::time::UnixMs> {
        HeadlessPlatform.boot_time()
    }
    fn try_lock(&self, name: &str) -> io::Result<Option<Box<dyn NamedLock>>> {
        HeadlessPlatform.try_lock(name)
    }
    fn autostart_status(&self) -> io::Result<bool> {
        Ok(self.autostart.load(Ordering::Relaxed))
    }
    fn set_autostart(&self, enabled: bool) -> io::Result<()> {
        self.autostart.store(enabled, Ordering::Relaxed);
        Ok(())
    }
    fn open_settings_dialog(
        &self,
        _view: &whisker_platform::settings::SettingsView,
    ) -> io::Result<Option<whisker_platform::settings::SettingsPatch>> {
        Ok(self.patch.lock().unwrap().take())
    }
    fn focus_onboard_nameplate(&self) {
        self.focus_calls.fetch_add(1, Ordering::Relaxed);
    }
}

#[test]
fn tray_menu_quit_exits_and_settings_dialog_applies_patch() {
    let _guard = SETTINGS_SESSION_TEST_LOCK.lock().unwrap();
    let dir = std::env::temp_dir().join(format!("voocat-r8-runtime-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let dirs = AppDirs { home: dir.clone() };
    dirs.ensure().unwrap();

    // 1. 托盘菜单选“退出 VooCat”（下标 3）：首次进入退出演出，再次选择立即跳过并干净退出。
    let (mut app_quit, rx_quit, script_quit) = app_with_window(vec![UiEvent::TrayMenu]);
    script_quit.menu_choice.set(Some(3));
    let mut tick = None;
    app_quit.step(&rx_quit, &mut tick).unwrap();
    assert_eq!(app_quit.exit_code, None);
    assert!(app_quit.world.is_departing());
    assert_eq!(script_quit.menus.get(), 1);
    script_quit.menu_choice.set(Some(3));
    script_quit.inbox.borrow_mut().push_back(UiEvent::TrayMenu);
    app_quit.step(&rx_quit, &mut tick).unwrap();
    assert_eq!(app_quit.exit_code, Some(0));
    assert_eq!(script_quit.menus.get(), 2);

    // 2. 设置面板保存后应更新音量、静音、开机自启、提醒表与大模型配置。
    let patch = whisker_platform::settings::SettingsPatch {
        llm_enabled: false,
        llm_provider: "glm".into(),
        llm_model: String::new(),
        llm_base_url: String::new(),
        llm_api_key: None,
        volume: 42,
        muted: true,
        autostart: true,
        wander: whisker_core::behavior::WanderFrequency::Off,
        do_not_disturb: false,
        gaze_mode: whisker_core::gaze::GazeMode::Action,
        shadow_style: whisker_platform::settings::ShadowStyleSetting::Dark,
        pomodoro_focus_mins: 40,
        pomodoro_break_mins: 8,
        data_dir: None,
        add_reminders: vec![whisker_platform::settings::NewReminder {
            text: "站起来走走".into(),
            every_minutes: 30,
            from: None,
            to: None,
            weekdays: None,
        }],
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
    let (mut app_cfg, rx_cfg, _script_cfg) = app_with_window(vec![UiEvent::OpenSettings]);
    app_cfg.dirs = dirs.clone();
    app_cfg.reminders_path = dirs.config_dir().join("reminders.json");
    app_cfg.platform = platform.clone();
    let mut tick2 = None;
    app_cfg.step(&rx_cfg, &mut tick2).unwrap();

    assert_eq!(app_cfg.settings.volume, 42);
    assert!(app_cfg.settings.muted);
    assert_eq!(app_cfg.settings.pomodoro_focus_mins, 40);
    assert_eq!(app_cfg.settings.pomodoro_break_mins, 8);
    assert_eq!(
        app_cfg.world.wander(),
        whisker_core::behavior::WanderFrequency::Off
    );
    assert_eq!(status::status(&app_cfg)["settings"]["volume"], 42);
    assert_eq!(status::status(&app_cfg)["settings"]["effective_volume"], 0);
    assert_eq!(status::status(&app_cfg)["settings"]["wander"], "off");
    assert!(platform.autostart_status().unwrap());
    assert_eq!(
        crate::reminders::load(&app_cfg.reminders_path)
            .unwrap()
            .len(),
        1
    );

    // 3. 控制管道 reload-settings 能重读磁盘上的最新音量。
    crate::settings::save(
        &dirs,
        &crate::settings::AppSettings {
            volume: 65,
            muted: false,
            wander: whisker_core::behavior::WanderFrequency::Normal,
            window_terrain: false,
            do_not_disturb: false,
            gaze_mode: whisker_core::gaze::GazeMode::Action,
            shadow_style: whisker_platform::settings::ShadowStyleSetting::Dark,
            pomodoro_focus_mins: 30,
            pomodoro_break_mins: 6,
            ..crate::settings::AppSettings::default()
        },
    )
    .unwrap();
    let parsed = control::parse(r#"{"cmd":"reload-settings"}"#).unwrap();
    let reply = control::handle(&mut app_cfg, parsed);
    assert_eq!(reply["ok"], true, "{reply}");
    assert_eq!(reply["volume"], 65);
    assert_eq!(reply["wander"], "normal");
    assert_eq!(reply["window_terrain"], false);
    assert_eq!(app_cfg.settings.effective_volume(), 65);
    assert_eq!(
        app_cfg.world.wander(),
        whisker_core::behavior::WanderFrequency::Normal
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn nameplate_click_refocuses_and_accepts_punctuation() {
    let platform = Arc::new(MockSettingsPlatform {
        autostart: AtomicBool::new(false),
        focus_calls: std::sync::atomic::AtomicUsize::new(0),
        patch: std::sync::Mutex::new(None),
    });
    let (mut app, rx, script) = app_with_window(vec![]);
    app.platform = platform.clone();
    let now = app.clock.mono();
    app.feed(vec![Event::OnboardStart {
        act: whisker_core::onboard::OnboardAct::Nameplate,
        replay: false,
        name: String::new(),
        now,
    }])
    .unwrap();
    script
        .inbox
        .borrow_mut()
        .push_back(UiEvent::LeftDown { x: 96, y: 60 });
    let mut tick = None;
    app.step(&rx, &mut tick).unwrap();
    assert_eq!(platform.focus_calls.load(Ordering::Relaxed), 1);

    // 标点符号与中英文混排均能通过铭牌校验并同步给内核状态机。
    app.submit_onboard_name("小·猫-1!", false).unwrap();
    assert_eq!(app.world.onboard_ui().unwrap().name_text, "小·猫-1!");
}

#[test]
fn hides_care_actions_and_reflects_checkmarks() {
    use whisker_core::{event::WeatherKind, pomodoro::Pomodoro};

    let mut settings = crate::settings::AppSettings::default();
    let idle = Pomodoro::default().status(MonoMs(0));
    let default_items =
        menu::build_context_menu(&settings, &idle, menu::CompanionMenuState::default());
    for hidden in ["摸摸头", "喂食", "喂水", "玩一会儿", "给零食"] {
        assert!(
            default_items.iter().all(|(text, _)| !text.contains(hidden)),
            "验证期不应展示照顾项 {hidden}"
        );
    }
    for moved in ["眼神配合动作", "窗顶地形"] {
        assert!(
            default_items.iter().all(|(text, _)| !text.contains(moved)),
            "{moved} 已移至调试窗口，不应出现在右键菜单"
        );
    }
    assert_eq!(default_items[0].0, "免打扰（固定空白区）");
    assert!(default_items[1].0.starts_with("散步频率："));
    for (label, act) in [
        ("开始番茄钟（25/5）", menu::ContextAction::PomodoroStart),
        (
            "喝水歇眼闹钟（15 分钟）",
            menu::ContextAction::ToggleQuickTimer,
        ),
        ("今日回顾", menu::ContextAction::DailyReview),
        ("本周陪伴周报", menu::ContextAction::WeeklyRecap),
        ("逗猫模式（激光红点）", menu::ContextAction::ToggleLaser),
        ("钻纸箱躲猫猫", menu::ContextAction::TogglePeekBox),
        ("丢毛线球", menu::ContextAction::ToggleYarnBall),
        ("晒太阳打盹", menu::ContextAction::ToggleSunbath),
        ("猫抓板解压", menu::ContextAction::ToggleScratch),
        ("专注呼吸放松", menu::ContextAction::ToggleBreathingGuide),
        ("放置小猫窝", menu::ContextAction::ToggleNest),
        ("摆出小花盆", menu::ContextAction::ToggleDeskPlant),
        ("给小花盆浇水", menu::ContextAction::WaterDeskPlant),
        ("复位猫窝/水碗位置", menu::ContextAction::ResetProps),
        ("踩踩屏幕", menu::ContextAction::TriggerPawprints),
        ("桌面微天气：晴", menu::ContextAction::CycleWeather),
        ("小配饰：无", menu::ContextAction::CycleAccessory),
        ("气泡皮肤：云朵默认", menu::ContextAction::CycleBubbleSkin),
        ("深夜月光柔化", menu::ContextAction::ToggleMoonlightTint),
        ("伴随白噪音：关", menu::ContextAction::CycleAmbientSound),
        ("白噪音音量：中", menu::ContextAction::CycleAmbientVolume),
        (
            "专注自动伴随音",
            menu::ContextAction::ToggleAmbientFollowPomodoro,
        ),
        ("一起喝水打卡", menu::ContextAction::DrinkTogether),
        ("今日心情打卡", menu::ContextAction::CycleDailyMood),
        ("喂小鱼干", menu::ContextAction::FeedFish),
        ("喂猫条", menu::ContextAction::FeedTube),
        ("拍一张贴纸", menu::ContextAction::ExportSticker),
        ("今日便签…", menu::ContextAction::StickyNotes),
        ("我的猫咪…", menu::ContextAction::PetProfile),
    ] {
        assert!(
            default_items
                .iter()
                .any(|(t, a)| t == label && *a == Some(act)),
            "缺少右键菜单项：{label}"
        );
    }

    settings.do_not_disturb = true;
    settings.ambient_volume = 85;
    settings.ambient_follow_pomodoro = true;
    settings.accessory = "bowtie".into();
    settings.bubble_skin = "warm-note".into();
    settings.moonlight_tint = true;
    let flipped = menu::build_context_menu(
        &settings,
        &idle,
        menu::CompanionMenuState {
            laser_active: true,
            peek_box_active: true,
            yarn_active: true,
            sunbath_active: true,
            scratch_active: true,
            breathing_active: true,
            nest_placed: true,
            plant_active: true,
            plant_stage: whisker_core::world::PlantStage::Leafy,
            plant_waterings: 3,
            weather: WeatherKind::Rain,
            quick_timer_remaining_mins: Some(12),
            today_mood: Some(crate::usage_summary::DailyMood::Calm),
        },
    );
    assert_eq!(flipped[0].0, "[x] 免打扰（固定空白区）");
    for (label, act) in [
        (
            "取消喝水歇眼闹钟（剩 12 分钟）",
            menu::ContextAction::ToggleQuickTimer,
        ),
        ("[x] 逗猫模式（激光红点）", menu::ContextAction::ToggleLaser),
        ("[x] 钻纸箱躲猫猫", menu::ContextAction::TogglePeekBox),
        ("[x] 丢毛线球", menu::ContextAction::ToggleYarnBall),
        ("[x] 晒太阳打盹", menu::ContextAction::ToggleSunbath),
        ("[x] 猫抓板解压", menu::ContextAction::ToggleScratch),
        ("停止呼吸引导", menu::ContextAction::ToggleBreathingGuide),
        ("收回小猫窝", menu::ContextAction::ToggleNest),
        (
            "收起小花盆（葱郁猫草）",
            menu::ContextAction::ToggleDeskPlant,
        ),
        ("给小花盆浇水（3次）", menu::ContextAction::WaterDeskPlant),
        ("桌面微天气：细雨", menu::ContextAction::CycleWeather),
        ("小配饰：酒红领结", menu::ContextAction::CycleAccessory),
        ("气泡皮肤：暖杏便签", menu::ContextAction::CycleBubbleSkin),
        ("[x] 深夜月光柔化", menu::ContextAction::ToggleMoonlightTint),
        ("白噪音音量：高", menu::ContextAction::CycleAmbientVolume),
        (
            "[x] 专注自动伴随音",
            menu::ContextAction::ToggleAmbientFollowPomodoro,
        ),
        ("今日心情：😌 平静", menu::ContextAction::CycleDailyMood),
    ] {
        assert!(
            flipped.iter().any(|(t, a)| t == label && *a == Some(act)),
            "缺少激活态菜单项：{label}"
        );
    }
}

#[test]
fn cycles_wander_frequency_in_order() {
    use whisker_core::behavior::WanderFrequency;
    assert_eq!(
        menu::next_wander(WanderFrequency::Rare),
        WanderFrequency::Normal
    );
    assert_eq!(
        menu::next_wander(WanderFrequency::Normal),
        WanderFrequency::Off
    );
    assert_eq!(
        menu::next_wander(WanderFrequency::Off),
        WanderFrequency::Rare
    );
}

#[test]
fn includes_quick_chat_before_debug_panel() {
    use whisker_core::pomodoro::Pomodoro;
    let idle = Pomodoro::default().status(MonoMs(0));
    let items = menu::build_context_menu(
        &crate::settings::AppSettings::default(),
        &idle,
        menu::CompanionMenuState::default(),
    );
    let chat_idx = items
        .iter()
        .position(|(label, act)| label == "聊一句…" && *act == Some(menu::ContextAction::QuickChat))
        .expect("右键菜单应包含快捷聊天入口");
    let debug_idx = items
        .iter()
        .position(|(label, _)| label == "调试面板…")
        .expect("右键菜单应包含调试面板入口");
    assert_eq!(chat_idx + 1, debug_idx);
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
    assert!(idle_items.iter().any(|(t, _)| t == "开始番茄钟（45/10）"));

    pomo.start(PomodoroConfig::new(25, 5), MonoMs(0));
    let focus_items = menu::build_context_menu(
        &settings,
        &pomo.status(MonoMs(48_000)),
        menu::CompanionMenuState::default(),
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
        menu::CompanionMenuState::default(),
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
        menu::CompanionMenuState::default(),
    );
    assert!(break_items.iter().any(|(t, _)| t == "番茄钟：休息中 04:50"));
}

#[test]
fn context_menu_pomodoro_and_daily_review_respect_gates() {
    use whisker_core::{
        apps::Category, perceive::FocusSpan, pomodoro::PomodoroPhase, time::UnixMs,
    };

    let dir = std::env::temp_dir().join(format!("voocat-r95-menu-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let dirs = AppDirs { home: dir.clone() };
    dirs.ensure().unwrap();

    let (mut app, _rx, script) = app_with_window(vec![]);
    app.dirs = dirs.clone();
    app.settings.pomodoro_focus_mins = 40;
    app.settings.pomodoro_break_mins = 8;

    let pick_action = |app: &mut App, target: menu::ContextAction| {
        let st = app.world.pomodoro_status(app.clock.mono());
        let idx = menu::build_context_menu(
            &app.settings,
            &st,
            menu::CompanionMenuState::from_world(&app.world),
        )
        .iter()
        .position(|(_, act)| *act == Some(target))
        .expect("菜单项必须存在");
        script.menu_choice.set(Some(idx));
        app.open_context_menu().unwrap();
    };

    // 1. 启动 -> 暂停 -> 恢复 -> 跳过 -> 结束番茄钟。
    pick_action(&mut app, menu::ContextAction::PomodoroStart);
    let st = app.world.pomodoro_status(app.clock.mono());
    assert_eq!(st.phase, PomodoroPhase::Focus);
    assert_eq!(st.config.focus_mins, 40);
    assert_eq!(st.config.break_mins, 8);

    pick_action(&mut app, menu::ContextAction::PomodoroPause);
    assert!(app.world.pomodoro_status(app.clock.mono()).paused);

    pick_action(&mut app, menu::ContextAction::PomodoroResume);
    assert!(!app.world.pomodoro_status(app.clock.mono()).paused);

    pick_action(&mut app, menu::ContextAction::PomodoroSkip);
    assert_eq!(
        app.world.pomodoro_status(app.clock.mono()).phase,
        PomodoroPhase::Break
    );

    pick_action(&mut app, menu::ContextAction::PomodoroStop);
    assert_eq!(
        app.world.pomodoro_status(app.clock.mono()).phase,
        PomodoroPhase::Idle
    );

    // 2. 今日回顾：无记录时输出温和短提示，有记录时输出含类目统计的猫咪口吻短气泡。
    pick_action(&mut app, menu::ContextAction::DailyReview);
    let empty_msg = app
        .world
        .speech(app.clock.mono())
        .expect("无记录时应显示温和短提示")
        .to_string();
    assert!(empty_msg.contains("打了个盹"), "空日文案异常：{empty_msg}");

    let now_unix = app.clock.unix();
    let offset = app.local_offset(app.clock.mono());
    let mut log = crate::usage_log::UsageLog::open(dirs.shared_dir().join("usage")).unwrap();
    log.append(
        &FocusSpan {
            app: "VS Code".into(),
            category: Category::Work,
            title: "main.rs".into(),
            start: UnixMs(now_unix.0.saturating_sub(45 * 60_000)),
            end: now_unix,
        },
        offset,
    )
    .unwrap();
    pick_action(&mut app, menu::ContextAction::DailyReview);
    let recap_msg = app
        .world
        .speech(app.clock.mono())
        .expect("有记录时应显示今日回顾气泡")
        .to_string();
    assert!(recap_msg.contains("工作"), "今日回顾文案异常：{recap_msg}");

    // 3. 密码框隐私门控期间触发今日回顾不得弹气泡。
    let now = app.clock.mono();
    app.feed(vec![Event::PasswordFocus { focused: true, now }])
        .unwrap();
    pick_action(&mut app, menu::ContextAction::DailyReview);
    assert!(
        app.world.speech(app.clock.mono()).is_none(),
        "密码框聚焦期间不得展示今日回顾气泡"
    );

    let _ = std::fs::remove_dir_all(&dir);
}
