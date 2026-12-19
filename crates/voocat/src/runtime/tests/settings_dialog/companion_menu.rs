//! 右键菜单逗猫激光红点、钻纸箱躲猫猫与「我的猫咪」显式记忆管理端到端集成测试。

use super::super::*;
use super::SETTINGS_SESSION_TEST_LOCK;

fn pick_companion_action(app: &mut App, script: &Script, target: menu::ContextAction) {
    let st = app.world.pomodoro_status(app.clock.mono());
    let idx = menu::build_context_menu(
        &app.settings,
        &st,
        app.world.laser_active(),
        app.world.peek_box_active(),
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
        Ok(Some(whisker_platform::pet_profile::PetProfilePatch {
            name: "糯米团".into(),
            breed: whisker_core::stats::Breed::Ragdoll,
            age_months: 24.0,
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

    // 4. 再次打开「我的猫咪…」：读取已有记忆，删一条、加一条，校验内存与 profile.json 同步更新。
    whisker_platform::pet_profile::set_dialog_opener(Some(Arc::new(|view| {
        assert_eq!(
            view.memories,
            vec!["喜欢热拿铁".to_string(), "讨厌香菜".to_string()]
        );
        Ok(Some(whisker_platform::pet_profile::PetProfilePatch {
            name: view.name.clone(),
            breed: view.breed,
            age_months: view.age_months,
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
