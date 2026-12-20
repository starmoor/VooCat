//! R110 右键菜单「专注呼吸放松」（ID-76）与「桌面小花盆」显隐/浇水（ID-79）离线回归测试。

use whisker_core::{
    apps::Category, event::Event, geom::Rect, perceive::WindowInfo, time::MonoMs, world::PlantStage,
};

use super::{App, AppDirs, app_with_window, menu};

fn pick_menu_action(
    app: &mut App,
    menu_choice: &std::cell::Cell<Option<usize>>,
    target: menu::ContextAction,
) {
    let now = app.clock.mono();
    let st = app.world.pomodoro_status(now);
    let state = menu::CompanionMenuState::from_world_at(&app.world, now);
    let idx = menu::build_context_menu(&app.settings, &st, state)
        .iter()
        .position(|(_, act)| *act == Some(target))
        .expect("右键菜单必须包含目标项");
    menu_choice.set(Some(idx));
    app.open_context_menu().unwrap();
}

fn label_of(app: &App, target: menu::ContextAction) -> String {
    let now = app.clock.mono();
    let st = app.world.pomodoro_status(now);
    let state = menu::CompanionMenuState::from_world_at(&app.world, now);
    menu::build_context_menu(&app.settings, &st, state)
        .into_iter()
        .find_map(|(label, act)| (act == Some(target)).then_some(label))
        .expect("右键菜单必须包含目标项")
}

#[test]
fn breathing_guide_menu_toggles_and_respects_gates() {
    let dir = std::env::temp_dir().join(format!("voocat-r110-breath-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let dirs = AppDirs { home: dir.clone() };
    dirs.ensure().unwrap();

    let (mut app, _rx, script) = app_with_window(vec![]);
    app.dirs = dirs;

    assert_eq!(
        label_of(&app, menu::ContextAction::ToggleBreathingGuide),
        "专注呼吸放松"
    );
    assert!(!app.world.breathing_active());

    // 1. 非静默态开启：状态进入激活，菜单切为「停止呼吸引导」，并给出轻柔引导气泡。
    pick_menu_action(
        &mut app,
        &script.menu_choice,
        menu::ContextAction::ToggleBreathingGuide,
    );
    assert!(app.world.breathing_active());
    assert_eq!(
        label_of(&app, menu::ContextAction::ToggleBreathingGuide),
        "停止呼吸引导"
    );
    let bubble = app
        .world
        .speech(app.clock.mono())
        .expect("非静默开启呼吸引导应弹出提示气泡");
    assert!(
        bubble.contains("吸气") && bubble.contains("呼气"),
        "{bubble}"
    );

    // 2. 再次点击关闭：退出呼吸引导，菜单恢复「专注呼吸放松」。
    pick_menu_action(
        &mut app,
        &script.menu_choice,
        menu::ContextAction::ToggleBreathingGuide,
    );
    assert!(!app.world.breathing_active());
    assert_eq!(
        label_of(&app, menu::ContextAction::ToggleBreathingGuide),
        "专注呼吸放松"
    );

    // 3. 密码框门控下点击：不启动、不弹气泡。
    let now = app.clock.mono();
    app.feed(vec![Event::PasswordFocus { focused: true, now }])
        .unwrap();
    pick_menu_action(
        &mut app,
        &script.menu_choice,
        menu::ContextAction::ToggleBreathingGuide,
    );
    assert!(!app.world.breathing_active());
    assert!(app.world.speech(app.clock.mono()).is_none());

    // 4. 全屏门控下点击：不启动、不弹气泡。
    let now2 = MonoMs(now.0 + 100);
    app.feed(vec![
        Event::PasswordFocus {
            focused: false,
            now: now2,
        },
        Event::Windows(vec![WindowInfo {
            id: 42,
            pid: 42,
            app: "Player".into(),
            title: "Fullscreen".into(),
            category: Category::Other,
            rect: Rect::new(0, 0, 1920, 1080),
            minimized: false,
            fullscreen: true,
        }]),
    ])
    .unwrap();
    pick_menu_action(
        &mut app,
        &script.menu_choice,
        menu::ContextAction::ToggleBreathingGuide,
    );
    assert!(!app.world.breathing_active());
    assert!(app.world.speech(app.clock.mono()).is_none());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn desk_plant_menu_toggles_waters_and_updates_labels() {
    let dir = std::env::temp_dir().join(format!("voocat-r110-plant-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let dirs = AppDirs { home: dir.clone() };
    dirs.ensure().unwrap();

    let (mut app, _rx, script) = app_with_window(vec![]);
    app.dirs = dirs;

    assert_eq!(
        label_of(&app, menu::ContextAction::ToggleDeskPlant),
        "摆出小花盆"
    );
    assert_eq!(
        label_of(&app, menu::ContextAction::WaterDeskPlant),
        "给小花盆浇水"
    );
    assert!(!app.world.plant_snapshot().active);
    assert_eq!(app.world.plant_snapshot().waterings, 0);

    // 1. 摆出小花盆：初始为小幼苗。
    pick_menu_action(
        &mut app,
        &script.menu_choice,
        menu::ContextAction::ToggleDeskPlant,
    );
    let snap = app.world.plant_snapshot();
    assert!(snap.active);
    assert_eq!(snap.stage, PlantStage::Seedling);
    assert_eq!(
        label_of(&app, menu::ContextAction::ToggleDeskPlant),
        "收起小花盆（小幼苗）"
    );

    // 2. 连续浇水 3 次：成长到葱郁猫草，菜单动态回显阶段与次数。
    for expected in 1..=3u16 {
        pick_menu_action(
            &mut app,
            &script.menu_choice,
            menu::ContextAction::WaterDeskPlant,
        );
        assert_eq!(app.world.plant_snapshot().waterings, expected);
    }
    let leafy = app.world.plant_snapshot();
    assert!(leafy.active);
    assert_eq!(leafy.stage, PlantStage::Leafy);
    assert_eq!(
        label_of(&app, menu::ContextAction::ToggleDeskPlant),
        "收起小花盆（葱郁猫草）"
    );
    assert_eq!(
        label_of(&app, menu::ContextAction::WaterDeskPlant),
        "给小花盆浇水（3次）"
    );

    // 3. 收起小花盆：active 变为 false，但成长次数与浇水文案保留。
    pick_menu_action(
        &mut app,
        &script.menu_choice,
        menu::ContextAction::ToggleDeskPlant,
    );
    let hidden = app.world.plant_snapshot();
    assert!(!hidden.active);
    assert_eq!(hidden.waterings, 3);
    assert_eq!(
        label_of(&app, menu::ContextAction::ToggleDeskPlant),
        "摆出小花盆"
    );
    assert_eq!(
        label_of(&app, menu::ContextAction::WaterDeskPlant),
        "给小花盆浇水（3次）"
    );

    // 4. 密码框门控下点击浇水：静默拦截，次数不变。
    let now = app.clock.mono();
    app.feed(vec![Event::PasswordFocus { focused: true, now }])
        .unwrap();
    pick_menu_action(
        &mut app,
        &script.menu_choice,
        menu::ContextAction::WaterDeskPlant,
    );
    assert_eq!(app.world.plant_snapshot().waterings, 3);
    assert!(!app.world.plant_snapshot().active);

    let _ = std::fs::remove_dir_all(&dir);
}
