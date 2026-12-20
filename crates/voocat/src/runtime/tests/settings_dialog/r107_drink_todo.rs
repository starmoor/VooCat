//! R107 一起喝水打卡（调试触发）、气泡皮肤与深夜月光柔化持久化的离线测试。

use whisker_platform::debug::DebugTrigger;

use super::*;

#[test]
fn drink_together_bubble_skin_and_moonlight_persist_and_gate() {
    let dir = std::env::temp_dir().join(format!("voocat-r107-menu-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let dirs = AppDirs { home: dir.clone() };
    dirs.ensure().unwrap();

    let (mut app, _rx, _script) = app_with_window(vec![]);
    app.dirs = dirs.clone();

    // 1. 气泡皮肤与深夜月光柔化持久化：default -> warm-note -> starlight -> default。
    assert_eq!(app.settings.bubble_skin, "default");
    for skin in ["warm-note", "starlight", "default"] {
        app.settings.bubble_skin = skin.to_string();
        crate::settings::save(&dirs, &app.settings).unwrap();
        assert_eq!(crate::settings::load(&dirs).unwrap().bubble_skin, skin);
    }

    assert!(!app.settings.moonlight_tint);
    app.settings.moonlight_tint = true;
    crate::settings::save(&dirs, &app.settings).unwrap();
    assert!(crate::settings::load(&dirs).unwrap().moonlight_tint);

    // 2. 调试触发一起喝水打卡触发喝水里程碑并弹温暖气泡；密码框聚焦期间严格静默拦截。
    let before = app.world.milestone_snapshot().drink_checkins;
    let now0 = app.clock.mono();
    app.handle_debug_trigger(DebugTrigger::DrinkTogether, now0)
        .unwrap();
    assert!(app.world.milestone_snapshot().drink_checkins > before);
    assert!(app.world.speech(app.clock.mono()).is_some());

    let now = app.clock.mono();
    app.feed(vec![Event::PasswordFocus { focused: true, now }])
        .unwrap();
    let gated_before = app.world.milestone_snapshot().drink_checkins;
    app.handle_debug_trigger(DebugTrigger::DrinkTogether, now)
        .unwrap();
    assert_eq!(app.world.milestone_snapshot().drink_checkins, gated_before);

    let _ = std::fs::remove_dir_all(&dir);
}
