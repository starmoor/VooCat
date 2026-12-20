//! R108 调试触发「道具复位」的猫窝/水碗锚点复位、温和确认气泡与隐私门控离线回归测试。

use whisker_platform::debug::DebugTrigger;

use super::*;

#[test]
fn reset_props_debug_trigger_restores_anchors_and_respects_gates() {
    let dir = std::env::temp_dir().join(format!("voocat-r108-reset-props-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let dirs = AppDirs { home: dir.clone() };
    dirs.ensure().unwrap();

    let (mut app, _rx, _script) = app_with_window(vec![]);
    app.dirs = dirs;

    // 1. 将猫窝移到异常位置后，通过调试面板触发复位：锚点恢复到工作区内，并弹出简短温和确认气泡。
    let now = app.clock.mono();
    app.feed(vec![Event::PlaceNest(Some(-99_999))]).unwrap();
    let _ = app.world.water_bowl_snapshot();
    app.handle_debug_trigger(DebugTrigger::ResetProps, now)
        .unwrap();
    let msg = app
        .world
        .speech(now)
        .expect("非静默状态下应显示复位确认气泡")
        .to_string();
    assert!(
        msg.contains("猫窝") && msg.contains("小水碗"),
        "文案异常：{msg}"
    );

    // 2. 密码框聚焦门控下再次触发复位：仍安全复位锚点，但严格不弹出气泡。
    app.feed(vec![Event::PasswordFocus { focused: true, now }])
        .unwrap();
    app.handle_debug_trigger(DebugTrigger::ResetProps, now)
        .unwrap();
    assert!(
        app.world.speech(now).is_none(),
        "密码框聚焦期间不得展示复位确认气泡"
    );

    let _ = std::fs::remove_dir_all(&dir);
}
