//! R107 一起喝水打卡、气泡皮肤循环切换与深夜月光柔化开关的运行时菜单及持久化离线测试。

use super::*;

#[test]
fn drink_together_bubble_skin_and_moonlight_menu_actions_persist_and_gate() {
    let dir = std::env::temp_dir().join(format!("voocat-r107-menu-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let dirs = AppDirs { home: dir.clone() };
    dirs.ensure().unwrap();

    let (mut app, _rx, script) = app_with_window(vec![]);
    app.dirs = dirs.clone();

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

    // 1. 气泡皮肤循环切换并落盘：default -> warm-note -> starlight -> default。
    assert_eq!(app.settings.bubble_skin, "default");
    pick_action(&mut app, menu::ContextAction::CycleBubbleSkin);
    assert_eq!(app.settings.bubble_skin, "warm-note");
    assert_eq!(
        crate::settings::load(&dirs).unwrap().bubble_skin,
        "warm-note"
    );

    pick_action(&mut app, menu::ContextAction::CycleBubbleSkin);
    assert_eq!(app.settings.bubble_skin, "starlight");
    assert_eq!(
        crate::settings::load(&dirs).unwrap().bubble_skin,
        "starlight"
    );

    pick_action(&mut app, menu::ContextAction::CycleBubbleSkin);
    assert_eq!(app.settings.bubble_skin, "default");

    // 2. 深夜月光柔化默认关闭，切换后正确持久化。
    assert!(!app.settings.moonlight_tint);
    pick_action(&mut app, menu::ContextAction::ToggleMoonlightTint);
    assert!(app.settings.moonlight_tint);
    assert!(crate::settings::load(&dirs).unwrap().moonlight_tint);

    // 3. 一起喝水打卡触发喝水里程碑并弹温暖气泡；密码框聚焦期间严格静默拦截。
    let before = app.world.milestone_snapshot().drink_checkins;
    pick_action(&mut app, menu::ContextAction::DrinkTogether);
    assert!(app.world.milestone_snapshot().drink_checkins > before);
    assert!(app.world.speech(app.clock.mono()).is_some());

    let now = app.clock.mono();
    app.feed(vec![Event::PasswordFocus { focused: true, now }])
        .unwrap();
    let gated_before = app.world.milestone_snapshot().drink_checkins;
    pick_action(&mut app, menu::ContextAction::DrinkTogether);
    assert_eq!(app.world.milestone_snapshot().drink_checkins, gated_before);

    let _ = std::fs::remove_dir_all(&dir);
}
