//! 右键小配饰循环切换与落盘、「我的猫咪」今日步数展示及右键喝水歇眼闹钟端到端单元测试。

use whisker_render::AccessoryKind;

use super::super::*;
use super::SETTINGS_SESSION_TEST_LOCK;

fn pick_action_at_now(app: &mut App, script: &Script, target: menu::ContextAction) {
    let now = app.clock.mono();
    let st = app.world.pomodoro_status(now);
    let idx = menu::build_context_menu(
        &app.settings,
        &st,
        menu::CompanionMenuState::from_world_at(&app.world, now),
    )
    .iter()
    .position(|(_, act)| *act == Some(target))
    .expect("菜单项必须存在");
    script.menu_choice.set(Some(idx));
    app.open_context_menu().unwrap();
}

#[test]
fn context_menu_cycles_accessory_persists_and_syncs_look() {
    let _guard = SETTINGS_SESSION_TEST_LOCK.lock().unwrap();
    let dir = std::env::temp_dir().join(format!("voocat-r105-acc-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let dirs = AppDirs { home: dir.clone() };
    dirs.ensure().unwrap();

    let (mut app, _rx, script) = app_with_window(vec![]);
    app.dirs = dirs.clone();

    assert_eq!(app.settings.accessory, "none");
    assert_eq!(app.look.accessory, AccessoryKind::None);

    let sequence = [
        ("bowtie", AccessoryKind::Bowtie, "酒红领结"),
        ("scarf", AccessoryKind::Scarf, "暖冬围巾"),
        ("straw-hat", AccessoryKind::StrawHat, "夏日草帽"),
        ("star-clip", AccessoryKind::StarClip, "星光发夹"),
        ("none", AccessoryKind::None, "摘下小配饰"),
    ];
    for (key, kind, keyword) in sequence {
        pick_action_at_now(&mut app, &script, menu::ContextAction::CycleAccessory);
        assert_eq!(app.settings.accessory, key);
        assert_eq!(app.look.accessory, kind);
        assert_eq!(crate::settings::load(&dirs).unwrap().accessory, key);
        let bubble = app
            .world
            .speech(app.clock.mono())
            .expect("切换配饰应展示反馈气泡")
            .to_string();
        assert!(bubble.contains(keyword), "配饰反馈文案异常：{bubble}");
    }

    // 密码框隐私门控期间仍允许切换落盘，但严格不弹气泡。
    app.world.dismiss_bubble();
    let now = app.clock.mono();
    app.feed(vec![Event::PasswordFocus { focused: true, now }])
        .unwrap();
    pick_action_at_now(&mut app, &script, menu::ContextAction::CycleAccessory);
    assert_eq!(app.settings.accessory, "bowtie");
    assert_eq!(app.look.accessory, AccessoryKind::Bowtie);
    assert!(
        app.world.speech(app.clock.mono()).is_none(),
        "密码框聚焦期间不得展示配饰提示气泡"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn pet_profile_receives_pedometer_summary_from_world_snapshot() {
    let _guard = SETTINGS_SESSION_TEST_LOCK.lock().unwrap();
    let dir = std::env::temp_dir().join(format!("voocat-r105-pedo-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let dirs = AppDirs { home: dir.clone() };
    dirs.ensure().unwrap();

    let (mut app, _rx, script) = app_with_window(vec![]);
    app.dirs = dirs.clone();

    let seen_pedometer = Arc::new(std::sync::Mutex::new(String::new()));
    let seen_clone = Arc::clone(&seen_pedometer);
    whisker_platform::pet_profile::set_dialog_opener(Some(Arc::new(move |view| {
        *seen_clone.lock().unwrap() = view.pedometer_summary.clone();
        Ok(None)
    })));
    pick_action_at_now(&mut app, &script, menu::ContextAction::PetProfile);
    whisker_platform::pet_profile::set_dialog_opener(None);

    let expected = {
        let snap = app.world.pedometer_snapshot();
        whisker_platform::pet_profile::format_pedometer_summary(
            snap.steps_today,
            snap.window_jumps_today,
        )
    };
    let actual = seen_pedometer.lock().unwrap().clone();
    assert_eq!(actual, expected);
    assert!(actual.contains("今日巡逻"), "步数摘要异常：{actual}");
    assert!(actual.contains("跳窗"), "步数摘要缺少跳窗文案：{actual}");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn context_menu_quick_timer_starts_displays_remaining_and_cancels_with_privacy_gate() {
    let (mut app, _rx, script) = app_with_window(vec![]);
    let start_now = app.clock.mono();

    // 1. 初始空闲态显示「喝水歇眼闹钟（15 分钟）」。
    let idle_items = menu::build_context_menu(
        &app.settings,
        &app.world.pomodoro_status(start_now),
        menu::CompanionMenuState::from_world_at(&app.world, start_now),
    );
    assert!(
        idle_items
            .iter()
            .any(|(t, a)| t == "喝水歇眼闹钟（15 分钟）"
                && *a == Some(menu::ContextAction::ToggleQuickTimer))
    );

    // 2. 点击启动 15 分钟喝水歇眼闹钟，验证核心状态、气泡与菜单剩余分钟标签。
    pick_action_at_now(&mut app, &script, menu::ContextAction::ToggleQuickTimer);
    let after_start = app.clock.mono();
    let st = app.world.quick_timer_status(after_start);
    assert!(st.active, "点击菜单后应启动快捷闹钟");
    assert_eq!(st.label, "喝口水歇歇眼~");
    let start_msg = app
        .world
        .speech(after_start)
        .expect("启动闹钟应展示气泡")
        .to_string();
    assert!(
        start_msg.contains("15 分钟"),
        "闹钟启动文案异常：{start_msg}"
    );

    let active_items = menu::build_context_menu(
        &app.settings,
        &app.world.pomodoro_status(after_start),
        menu::CompanionMenuState::from_world_at(&app.world, after_start),
    );
    assert!(
        active_items
            .iter()
            .any(|(t, a)| t == "取消喝水歇眼闹钟（剩 15 分钟）"
                && *a == Some(menu::ContextAction::ToggleQuickTimer)),
        "激活态菜单项异常：{active_items:?}"
    );

    // 3. 再次点击取消闹钟。
    pick_action_at_now(&mut app, &script, menu::ContextAction::ToggleQuickTimer);
    let after_cancel = app.clock.mono();
    assert!(!app.world.quick_timer_status(after_cancel).active);
    let cancel_msg = app
        .world
        .speech(after_cancel)
        .expect("取消闹钟应展示气泡")
        .to_string();
    assert!(cancel_msg.contains("已取消"), "取消文案异常：{cancel_msg}");

    // 4. 密码框隐私门控期间启动/取消闹钟不得弹出气泡。
    app.world.dismiss_bubble();
    let gate_now = app.clock.mono();
    app.feed(vec![Event::PasswordFocus {
        focused: true,
        now: gate_now,
    }])
    .unwrap();
    pick_action_at_now(&mut app, &script, menu::ContextAction::ToggleQuickTimer);
    assert!(app.world.quick_timer_status(app.clock.mono()).active);
    assert!(
        app.world.speech(app.clock.mono()).is_none(),
        "密码框聚焦期间不得弹出快捷闹钟提示气泡"
    );
}

#[test]
fn accessory_survives_mod_look_reload_and_profile_receives_focus_week_bar() {
    let _guard = SETTINGS_SESSION_TEST_LOCK.lock().unwrap();
    let dir = std::env::temp_dir().join(format!("voocat-r106-acc-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let dirs = AppDirs { home: dir.clone() };
    dirs.ensure().unwrap();

    let (mut app, _rx, script) = app_with_window(vec![]);
    app.dirs = dirs.clone();
    app.settings.accessory = "scarf".into();
    assert_eq!(app.settings.accessory_kind(), AccessoryKind::Scarf);
    app.apply_mod_look();
    assert_eq!(
        app.look.accessory,
        AccessoryKind::Scarf,
        "apply_mod_look 不得丢弃已保存的小配饰"
    );

    let seen_bar = Arc::new(std::sync::Mutex::new(String::new()));
    let seen_clone = Arc::clone(&seen_bar);
    whisker_platform::pet_profile::set_dialog_opener(Some(Arc::new(move |view| {
        *seen_clone.lock().unwrap() = view.focus_week_bar.clone();
        Ok(None)
    })));
    pick_action_at_now(&mut app, &script, menu::ContextAction::PetProfile);
    whisker_platform::pet_profile::set_dialog_opener(None);
    let bar = seen_bar.lock().unwrap().clone();
    assert!(
        bar.contains("暂无记录") || bar.contains("天/"),
        "PetProfileView.focus_week_bar 应已注入：{bar}"
    );

    let _ = std::fs::remove_dir_all(&dir);
}
