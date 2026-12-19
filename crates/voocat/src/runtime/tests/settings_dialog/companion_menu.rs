//! 右键菜单逗猫激光红点、钻纸箱躲猫猫与「我的猫咪」显式记忆管理端到端集成测试。

use super::super::*;
use super::SETTINGS_SESSION_TEST_LOCK;

fn pick_companion_action(app: &mut App, script: &Script, target: menu::ContextAction) {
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
}

#[test]
fn context_menu_toggles_laser_peek_box_and_persists_pet_profile_memories() {
    let _guard = SETTINGS_SESSION_TEST_LOCK.lock().unwrap();
    let dir = std::env::temp_dir().join(format!("voocat-r97-menu-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let dirs = AppDirs { home: dir.clone() };
    dirs.ensure().unwrap();

    let (mut app, _rx, script) = app_with_window(vec![]);
    app.dirs = dirs.clone();
    std::fs::create_dir_all(dirs.instance_dir(&app.id)).unwrap();
    app.profile_path = dirs.instance_dir(&app.id).join("profile.json");

    // 1. 开启与关闭逗猫激光红点模式。
    assert!(!app.world.laser_active());
    pick_companion_action(&mut app, &script, menu::ContextAction::ToggleLaser);
    assert!(app.world.laser_active());
    let on_msg = app
        .world
        .speech(app.clock.mono())
        .expect("开启激光红点应展示状态气泡")
        .to_string();
    assert!(
        on_msg.contains("激光红点已开"),
        "激光开启文案异常：{on_msg}"
    );
    pick_companion_action(&mut app, &script, menu::ContextAction::ToggleLaser);
    assert!(!app.world.laser_active());

    // 2. 开启与关闭钻纸箱躲猫猫，并验证密码框门控下不弹气泡。
    assert!(!app.world.peek_box_active());
    pick_companion_action(&mut app, &script, menu::ContextAction::TogglePeekBox);
    assert!(app.world.peek_box_active());
    let box_msg = app
        .world
        .speech(app.clock.mono())
        .expect("钻纸箱应展示状态气泡")
        .to_string();
    assert!(box_msg.contains("钻进纸箱"), "钻纸箱文案异常：{box_msg}");
    pick_companion_action(&mut app, &script, menu::ContextAction::TogglePeekBox);
    assert!(!app.world.peek_box_active());

    let now = app.clock.mono();
    app.feed(vec![Event::PasswordFocus { focused: true, now }])
        .unwrap();
    pick_companion_action(&mut app, &script, menu::ContextAction::TogglePeekBox);
    assert!(!app.world.peek_box_active());
    assert!(
        app.world.speech(app.clock.mono()).is_none(),
        "密码框聚焦期间不得展示钻纸箱提示气泡"
    );
    app.feed(vec![Event::PasswordFocus {
        focused: false,
        now,
    }])
    .unwrap();

    // 3. 首次打开「我的猫咪…」（尚无 profile.json）：保存猫名、品种、猫龄并新增两条显式记忆。
    let seen_days = Arc::new(std::sync::atomic::AtomicU32::new(0));
    let seen_days_clone = Arc::clone(&seen_days);
    whisker_platform::pet_profile::set_dialog_opener(Some(Arc::new(move |view| {
        seen_days_clone.store(view.companion_days, Ordering::Relaxed);
        assert!(view.memories.is_empty());
        assert!(
            view.badges.iter().any(|b| b == "初遇同行"),
            "{:?}",
            view.badges
        );
        assert_eq!(view.personality_clinginess, 50);
        assert_eq!(view.personality_tsundere, 30);
        assert_eq!(view.personality_chattiness, 50);
        Ok(Some(whisker_platform::pet_profile::PetProfilePatch {
            name: "糯米团".into(),
            breed: whisker_core::stats::Breed::Ragdoll,
            age_months: 24.0,
            personality_clinginess: 82,
            personality_tsundere: 15,
            personality_chattiness: 76,
            add_memories: vec!["喜欢热拿铁".into(), "讨厌香菜".into()],
            remove_memories: vec![],
        }))
    })));
    pick_companion_action(&mut app, &script, menu::ContextAction::PetProfile);
    whisker_platform::pet_profile::set_dialog_opener(None);

    assert!(seen_days.load(Ordering::Relaxed) >= 1);
    assert_eq!(app.persona.name, "糯米团");
    assert_eq!(app.world.breed(), whisker_core::stats::Breed::Ragdoll);
    assert!((app.world.age_months() - 24.0).abs() < 0.01);
    assert_eq!(
        app.memory_without_brain.notes,
        vec!["喜欢热拿铁".to_string(), "讨厌香菜".to_string()]
    );

    let saved_profile = crate::profile::load(&app.profile_path)
        .unwrap()
        .expect("profile.json 应已落盘");
    assert_eq!(
        saved_profile.breed.as_deref(),
        Some(whisker_core::stats::Breed::Ragdoll.as_str())
    );
    assert!((saved_profile.age_months.unwrap() - 24.0).abs() < 0.01);
    assert_eq!(
        saved_profile.memory,
        vec!["喜欢热拿铁".to_string(), "讨厌香菜".to_string()]
    );
    let saved_persona = std::fs::read_to_string(dirs.config_dir().join("persona.toml"))
        .expect("persona.toml 应已落盘");
    assert!(saved_persona.contains("糯米团"));

    assert_eq!(app.settings.personality_clinginess, 82);
    assert_eq!(app.settings.personality_tsundere, 15);
    assert_eq!(app.settings.personality_chattiness, 76);
    let saved_settings = crate::settings::load(&dirs).unwrap();
    assert_eq!(saved_settings.personality_clinginess, 82);
    assert_eq!(saved_settings.personality_tsundere, 15);
    assert_eq!(saved_settings.personality_chattiness, 76);

    // 4. 再次打开「我的猫咪…」：读取已有记忆与性格值，删一条、加一条，校验内存与 profile.json 同步更新。
    whisker_platform::pet_profile::set_dialog_opener(Some(Arc::new(|view| {
        assert_eq!(
            view.memories,
            vec!["喜欢热拿铁".to_string(), "讨厌香菜".to_string()]
        );
        assert_eq!(view.personality_clinginess, 82);
        assert_eq!(view.personality_tsundere, 15);
        assert_eq!(view.personality_chattiness, 76);
        Ok(Some(whisker_platform::pet_profile::PetProfilePatch {
            name: view.name.clone(),
            breed: view.breed,
            age_months: view.age_months,
            personality_clinginess: view.personality_clinginess,
            personality_tsundere: view.personality_tsundere,
            personality_chattiness: view.personality_chattiness,
            add_memories: vec!["周末爱晒太阳".into()],
            remove_memories: vec!["讨厌香菜".into()],
        }))
    })));
    pick_companion_action(&mut app, &script, menu::ContextAction::PetProfile);
    whisker_platform::pet_profile::set_dialog_opener(None);

    assert_eq!(
        app.memory_without_brain.notes,
        vec!["喜欢热拿铁".to_string(), "周末爱晒太阳".to_string()]
    );
    let reloaded = crate::profile::load(&app.profile_path)
        .unwrap()
        .expect("更新后的 profile.json 应存在");
    assert_eq!(
        reloaded.memory,
        vec!["喜欢热拿铁".to_string(), "周末爱晒太阳".to_string()]
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn context_menu_feeds_treats_and_care_nudge_wiring_respects_gates() {
    use whisker_core::{
        event::TreatKind,
        pomodoro::PomodoroCommand,
        time::LocalDay,
        world::{CARE_NUDGE_COOLDOWN_MS, CareNudgeKind, HolidayKind},
    };

    let (mut app, _rx, script) = app_with_window(vec![]);
    app.reset_care_runtime_state();

    // 1. 右键菜单喂小鱼干与喂猫条：正常态触发投喂演出与计数递增。
    assert!(!app.world.treat_active());
    pick_companion_action(&mut app, &script, menu::ContextAction::FeedFish);
    assert!(app.world.treat_active());
    assert_eq!(app.world.treat_status().kind, Some(TreatKind::Fish));
    assert_eq!(app.world.treat_status().fed_count, 1);

    pick_companion_action(&mut app, &script, menu::ContextAction::FeedTube);
    assert!(app.world.treat_active());
    assert_eq!(app.world.treat_status().kind, Some(TreatKind::Tube));
    assert_eq!(app.world.treat_status().fed_count, 2);

    // 2. 密码框隐私门控期间静默拦截投喂，不增加投喂计数且不弹气泡。
    let now = app.clock.mono();
    app.feed(vec![Event::PasswordFocus { focused: true, now }])
        .unwrap();
    app.world.dismiss_bubble();
    pick_companion_action(&mut app, &script, menu::ContextAction::FeedFish);
    assert_eq!(app.world.treat_status().fed_count, 2);
    assert!(app.world.speech(app.clock.mono()).is_none());
    app.feed(vec![Event::PasswordFocus {
        focused: false,
        now,
    }])
    .unwrap();
    for step in 1..=6 {
        app.feed(vec![Event::Tick {
            now: MonoMs(now.0 + step * 500),
        }])
        .unwrap();
    }

    // 3. 纪念日 / 节假日彩蛋与久坐关怀运行时接线：免打扰与番茄钟专注门控下静默不消耗名额。
    app.settings.do_not_disturb = true;
    app.apply_world_settings();
    let blocked =
        app.evaluate_care_nudge_with(LocalDay(20_261_225), 10, 0, None, 0, MonoMs(10_000));
    assert!(blocked.is_none(), "免打扰期间不得弹出节日彩蛋");

    app.settings.do_not_disturb = false;
    app.apply_world_settings();
    let cfg = app.settings.pomodoro_config();
    app.world.note_mono(MonoMs(11_000));
    app.feed(vec![Event::Pomodoro(PomodoroCommand::Start(cfg))])
        .unwrap();
    let blocked_pomo =
        app.evaluate_care_nudge_with(LocalDay(20_261_225), 10, 0, None, 100, MonoMs(12_000));
    assert!(blocked_pomo.is_none(), "番茄钟静默专注期间不得弹出关怀");
    app.feed(vec![Event::Pomodoro(PomodoroCommand::Stop)])
        .unwrap();
    app.world.dismiss_bubble();

    // 解除门控后命中圣诞节彩蛋，且同日不重复触发。
    let holiday = app
        .evaluate_care_nudge_with(LocalDay(20_261_225), 10, 0, None, 0, MonoMs(20_000))
        .expect("解除门控后应触发圣诞节彩蛋");
    assert_eq!(holiday.kind, CareNudgeKind::Holiday(HolidayKind::Christmas));
    assert_eq!(app.world.speech(MonoMs(20_000)), Some(holiday.message));
    app.world.dismiss_bubble();

    // 同日久坐 95 分钟触发久坐关怀，冷却期内不刷屏，满冷却后可再次触发。
    let sedentary = app
        .evaluate_care_nudge_with(LocalDay(20_261_225), 14, 0, None, 95, MonoMs(30_000))
        .expect("连续活跃 95 分钟应触发久坐关怀");
    assert_eq!(sedentary.kind, CareNudgeKind::SedentaryBreak);
    app.world.dismiss_bubble();

    assert!(
        app.evaluate_care_nudge_with(
            LocalDay(20_261_225),
            14,
            30,
            None,
            120,
            MonoMs(30_000 + CARE_NUDGE_COOLDOWN_MS - 1),
        )
        .is_none(),
        "60 分钟冷却期内不得重复触发久坐关怀"
    );
    let after_cd = app
        .evaluate_care_nudge_with(
            LocalDay(20_261_225),
            23,
            40,
            None,
            25,
            MonoMs(30_000 + CARE_NUDGE_COOLDOWN_MS),
        )
        .expect("满冷却且深夜活跃应触发早睡关怀");
    assert_eq!(after_cd.kind, CareNudgeKind::LateNightRest);
    app.reset_care_runtime_state();
}

#[test]
fn context_menu_toggles_yarn_ball_and_persists_sticky_notes_with_celebration() {
    let _guard = SETTINGS_SESSION_TEST_LOCK.lock().unwrap();
    let dir = std::env::temp_dir().join(format!("voocat-r99-menu-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let dirs = AppDirs { home: dir.clone() };
    dirs.ensure().unwrap();

    let (mut app, _rx, script) = app_with_window(vec![]);
    app.dirs = dirs.clone();

    // 1. 右键菜单切换「丢毛线球」：开启与关闭。
    assert!(app.world.yarn_visual_state().is_none());
    pick_companion_action(&mut app, &script, menu::ContextAction::ToggleYarnBall);
    assert!(app.world.yarn_visual_state().is_some());
    let on_msg = app
        .world
        .speech(app.clock.mono())
        .expect("开启毛线球应展示状态气泡")
        .to_string();
    assert!(on_msg.contains("毛线球"), "毛线球文案异常：{on_msg}");
    pick_companion_action(&mut app, &script, menu::ContextAction::ToggleYarnBall);
    assert!(app.world.yarn_visual_state().is_none());

    // 2. 右键菜单打开「今日便签…」：新增两条小目标并完成其中一条，校验落盘与单条庆贺气泡。
    whisker_platform::sticky_notes::set_dialog_opener(Some(Arc::new(|initial| {
        assert!(initial.items.is_empty());
        let mut next = initial.clone();
        next.add("整理发布清单").unwrap();
        next.add("补齐单元测试").unwrap();
        next.toggle(0);
        Ok(Some(next))
    })));
    pick_companion_action(&mut app, &script, menu::ContextAction::StickyNotes);
    whisker_platform::sticky_notes::set_dialog_opener(None);

    let saved_path = dirs.home.join("sticky_notes.json");
    assert!(saved_path.exists(), "sticky_notes.json 应已落盘");
    let one_done_msg = app
        .world
        .speech(app.clock.mono())
        .expect("新完成目标应触发猫咪庆贺气泡")
        .to_string();
    assert!(
        one_done_msg.contains("1/2"),
        "单条完成庆贺文案异常：{one_done_msg}"
    );

    // 3. 再次打开「今日便签…」：读取已落盘目标并完成最后一条，触发全完成惊喜夸奖。
    whisker_platform::sticky_notes::set_dialog_opener(Some(Arc::new(|initial| {
        assert_eq!(initial.items.len(), 2);
        assert!(initial.items[0].done);
        let mut next = initial.clone();
        next.toggle(1);
        Ok(Some(next))
    })));
    pick_companion_action(&mut app, &script, menu::ContextAction::StickyNotes);
    whisker_platform::sticky_notes::set_dialog_opener(None);

    let all_done_msg = app
        .world
        .speech(app.clock.mono())
        .expect("全部完成应触发惊喜夸奖气泡")
        .to_string();
    assert!(
        all_done_msg.contains("小红花"),
        "全完成夸奖文案异常：{all_done_msg}"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn context_menu_cycles_micro_weather_and_respects_privacy_gate() {
    use whisker_core::event::WeatherKind;

    let (mut app, _rx, script) = app_with_window(vec![]);
    assert_eq!(app.world.weather_kind(), WeatherKind::Clear);

    let expected = [
        (WeatherKind::Sunbeam, "晴光"),
        (WeatherKind::Rain, "细雨"),
        (WeatherKind::Snow, "雪花"),
        (WeatherKind::Leaves, "落叶"),
        (WeatherKind::Clear, "放晴"),
    ];
    for (want_kind, keyword) in expected {
        pick_companion_action(&mut app, &script, menu::ContextAction::CycleWeather);
        assert_eq!(app.world.weather_kind(), want_kind);
        let bubble = app
            .world
            .speech(app.clock.mono())
            .expect("切换桌面微天气应展示克制气泡")
            .to_string();
        assert!(bubble.contains(keyword), "微天气气泡文案异常：{bubble}");
    }

    // 密码框聚焦门控下仍可切回状态但不得弹气泡。
    let now = app.clock.mono();
    app.world.dismiss_bubble();
    app.feed(vec![Event::PasswordFocus { focused: true, now }])
        .unwrap();
    pick_companion_action(&mut app, &script, menu::ContextAction::CycleWeather);
    assert_eq!(app.world.weather_kind(), WeatherKind::Sunbeam);
    assert!(
        app.world.speech(app.clock.mono()).is_none(),
        "密码框聚焦期间不得弹出微天气气泡"
    );
}

#[test]
fn context_menu_routes_env_acts_real_milestone_badges_and_sticker_export_gate() {
    let _guard = SETTINGS_SESSION_TEST_LOCK.lock().unwrap();
    let dir = std::env::temp_dir().join(format!("voocat-r101-menu-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let dirs = AppDirs { home: dir.clone() };
    dirs.ensure().unwrap();

    let (mut app, _rx, script) = app_with_window(vec![]);
    app.dirs = dirs.clone();

    // 1. 晒太阳打盹与猫抓板解压右键切换 + 停止。
    assert!(!app.world.env_act_status().sunbath_active);
    pick_companion_action(&mut app, &script, menu::ContextAction::ToggleSunbath);
    assert!(app.world.env_act_status().sunbath_active);
    pick_companion_action(&mut app, &script, menu::ContextAction::ToggleSunbath);
    assert!(!app.world.env_act_status().sunbath_active);

    pick_companion_action(&mut app, &script, menu::ContextAction::ToggleScratch);
    assert!(app.world.env_act_status().scratch_active);
    pick_companion_action(&mut app, &script, menu::ContextAction::ToggleScratch);
    assert!(!app.world.env_act_status().scratch_active);
    pick_companion_action(&mut app, &script, menu::ContextAction::FeedFish);

    // 2. 打开「我的猫咪…」校验真实 MilestoneSnapshot 派生的互动徽章。
    let seen_badges = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let seen_clone = Arc::clone(&seen_badges);
    whisker_platform::pet_profile::set_dialog_opener(Some(Arc::new(move |view| {
        *seen_clone.lock().unwrap() = view.badges.clone();
        Ok(None)
    })));
    pick_companion_action(&mut app, &script, menu::ContextAction::PetProfile);
    whisker_platform::pet_profile::set_dialog_opener(None);
    let badges = seen_badges.lock().unwrap().clone();
    for expected in ["暖阳打盹王", "抓板解压官", "零食鉴赏家"] {
        assert!(
            badges.iter().any(|b| b == expected),
            "缺少真实里程碑徽章 {expected}：{badges:?}"
        );
    }

    // 3. 右键「拍一张贴纸」：正常态导出 384×384 透明 PNG 并轻声提示；密码框门控下静默拦截。
    pick_companion_action(&mut app, &script, menu::ContextAction::ExportSticker);
    let stickers_dir = dirs.home.join("stickers");
    let files: Vec<_> = std::fs::read_dir(&stickers_dir)
        .expect("stickers 目录应已自动创建")
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .collect();
    assert_eq!(files.len(), 1, "应导出 1 张贴纸 PNG");
    let bytes = std::fs::read(&files[0]).unwrap();
    assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
    let w = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    let h = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
    assert_eq!((w, h), (384, 384));
    let msg = app
        .world
        .speech(app.clock.mono())
        .expect("导出成功后应提示")
        .to_string();
    assert!(msg.contains("stickers"), "贴纸提示文案异常：{msg}");

    let now = app.clock.mono();
    app.world.dismiss_bubble();
    app.feed(vec![Event::PasswordFocus { focused: true, now }])
        .unwrap();
    pick_companion_action(&mut app, &script, menu::ContextAction::ExportSticker);
    let count_after_gate = std::fs::read_dir(&stickers_dir).unwrap().count();
    assert_eq!(count_after_gate, 1, "密码框门控期间不得导出贴纸");
    assert!(
        app.world.speech(app.clock.mono()).is_none(),
        "密码框门控期间不得弹气泡"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn context_menu_cycles_ambient_sound_and_shows_redacted_weekly_recap() {
    use crate::settings::AmbientSoundSetting;
    use whisker_core::{apps::Category, event::WeatherKind, perceive::FocusSpan, time::UnixMs};
    use whisker_platform::sound::AmbientSoundKind;

    let _guard = SETTINGS_SESSION_TEST_LOCK.lock().unwrap();
    let dir = std::env::temp_dir().join(format!("voocat-r102-menu-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let dirs = AppDirs { home: dir.clone() };
    dirs.ensure().unwrap();

    let (mut app, _rx, script) = app_with_window(vec![]);
    app.dirs = dirs.clone();

    // 1. 伴随白噪音右键循环：关 -> 呼噜 -> 细雨 -> 暖阳 -> 随天气 -> 关，校验落盘与静默门控。
    assert_eq!(app.settings.ambient_sound, AmbientSoundSetting::Off);
    for (want_setting, want_kind) in [
        (AmbientSoundSetting::Purr, AmbientSoundKind::Purr),
        (AmbientSoundSetting::Rain, AmbientSoundKind::Rain),
        (AmbientSoundSetting::Sunbeam, AmbientSoundKind::Sunbeam),
    ] {
        pick_companion_action(&mut app, &script, menu::ContextAction::CycleAmbientSound);
        assert_eq!(app.settings.ambient_sound, want_setting);
        assert_eq!(app.active_ambient_sound(), want_kind);
        assert_eq!(
            crate::settings::load(&dirs).unwrap().ambient_sound,
            want_setting
        );
    }

    // 切到 Auto：晴天时为 Off，切微天气为细雨时解析为 Rain。
    pick_companion_action(&mut app, &script, menu::ContextAction::CycleAmbientSound);
    assert_eq!(app.settings.ambient_sound, AmbientSoundSetting::Auto);
    assert_eq!(app.active_ambient_sound(), AmbientSoundKind::Off);
    app.feed(vec![Event::Weather(WeatherKind::Rain)]).unwrap();
    assert_eq!(app.active_ambient_sound(), AmbientSoundKind::Rain);

    // 静音与免打扰静默态下严格不发声。
    app.settings.muted = true;
    assert_eq!(app.active_ambient_sound(), AmbientSoundKind::Off);
    app.settings.muted = false;
    app.settings.do_not_disturb = true;
    assert_eq!(app.active_ambient_sound(), AmbientSoundKind::Off);
    app.settings.do_not_disturb = false;

    // 密码框聚焦期间严格不发声。
    let now = app.clock.mono();
    app.feed(vec![Event::PasswordFocus { focused: true, now }])
        .unwrap();
    assert_eq!(app.active_ambient_sound(), AmbientSoundKind::Off);
    app.feed(vec![Event::PasswordFocus {
        focused: false,
        now,
    }])
    .unwrap();
    for step in 1..=6 {
        app.feed(vec![Event::Tick {
            now: MonoMs(now.0 + step * 500),
        }])
        .unwrap();
    }

    // 再次点击回到关。
    pick_companion_action(&mut app, &script, menu::ContextAction::CycleAmbientSound);
    assert_eq!(app.settings.ambient_sound, AmbientSoundSetting::Off);

    // 2. 本周陪伴周报：写入带敏感标题的近 7 天记录 + 投喂里程碑，校验脱敏汇总与零标题泄露。
    let now_unix = app.clock.unix();
    let offset = app.local_offset(app.clock.mono());
    let mut log = crate::usage_log::UsageLog::open(dirs.shared_dir().join("usage")).unwrap();
    log.append(
        &FocusSpan {
            app: "TopSecretApp.exe".into(),
            category: Category::Work,
            title: "绝密工资单-2026.xlsx".into(),
            start: UnixMs(now_unix.0.saturating_sub(90 * 60_000)),
            end: now_unix,
        },
        offset,
    )
    .unwrap();
    pick_companion_action(&mut app, &script, menu::ContextAction::FeedFish);
    pick_companion_action(&mut app, &script, menu::ContextAction::WeeklyRecap);
    let recap_msg = app
        .world
        .speech(app.clock.mono())
        .expect("本周陪伴周报应展示气泡")
        .to_string();
    assert!(recap_msg.contains("工作"), "{recap_msg}");
    assert!(recap_msg.contains("零食"), "{recap_msg}");
    assert!(!recap_msg.contains("TopSecretApp"), "{recap_msg}");
    assert!(!recap_msg.contains("绝密工资单"), "{recap_msg}");

    // 密码框门控下触发周报不得弹出气泡。
    app.world.dismiss_bubble();
    let gate_now = app.clock.mono();
    app.feed(vec![Event::PasswordFocus {
        focused: true,
        now: gate_now,
    }])
    .unwrap();
    pick_companion_action(&mut app, &script, menu::ContextAction::WeeklyRecap);
    assert!(
        app.world.speech(app.clock.mono()).is_none(),
        "密码框聚焦期间不得弹出陪伴周报气泡"
    );

    let _ = std::fs::remove_dir_all(&dir);
}
