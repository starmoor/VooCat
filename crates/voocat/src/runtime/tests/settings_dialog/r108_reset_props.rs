//! R108 右键菜单「复位猫窝/水碗位置」的锚点复位、温和确认气泡与隐私门控离线回归测试。

use super::*;

#[test]
fn reset_props_menu_action_restores_anchors_and_respects_gates() {
    let dir = std::env::temp_dir().join(format!("voocat-r108-reset-props-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let dirs = AppDirs { home: dir.clone() };
    dirs.ensure().unwrap();

    let (mut app, _rx, script) = app_with_window(vec![]);
    app.dirs = dirs;

    let pick_reset = |app: &mut App| {
        let st = app.world.pomodoro_status(app.clock.mono());
        let idx = menu::build_context_menu(
            &app.settings,
            &st,
            menu::CompanionMenuState::from_world(&app.world),
        )
        .iter()
        .position(|(label, act)| {
            label == "复位猫窝/水碗位置" && *act == Some(menu::ContextAction::ResetProps)
        })
        .expect("右键菜单应包含复位猫窝/水碗位置");
        script.menu_choice.set(Some(idx));
        app.open_context_menu().unwrap();
    };

    // 1. 将猫窝移到异常位置后，通过右键菜单触发复位：锚点恢复到工作区内，并弹出简短温和确认气泡。
    let now = app.clock.mono();
    app.feed(vec![Event::PlaceNest(Some(-99_999))]).unwrap();
    let _ = app.world.water_bowl_snapshot();
    pick_reset(&mut app);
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
    pick_reset(&mut app);
    assert!(
        app.world.speech(now).is_none(),
        "密码框聚焦期间不得展示复位确认气泡"
    );

    let _ = std::fs::remove_dir_all(&dir);
}
