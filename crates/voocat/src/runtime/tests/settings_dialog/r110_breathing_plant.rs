//! R110 调试触发「呼吸放松」（ID-76）与「桌面小花盆」显隐/浇水（ID-79）离线回归测试。

use whisker_core::{
    apps::Category, event::Event, geom::Rect, perceive::WindowInfo, time::MonoMs, world::PlantStage,
};
use whisker_platform::debug::DebugTrigger;

use super::{AppDirs, app_with_window};

#[test]
fn breathing_guide_trigger_toggles_and_respects_gates() {
    let dir = std::env::temp_dir().join(format!("voocat-r110-breath-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let dirs = AppDirs { home: dir.clone() };
    dirs.ensure().unwrap();

    let (mut app, _rx, _script) = app_with_window(vec![]);
    app.dirs = dirs;

    assert!(!app.world.breathing_active());

    // 1. 非静默态开启：状态进入激活，并给出轻柔引导气泡。
    let t0 = app.clock.mono();
    app.handle_debug_trigger(DebugTrigger::ToggleBreathingGuide, t0)
        .unwrap();
    assert!(app.world.breathing_active());
    let bubble = app
        .world
        .speech(app.clock.mono())
        .expect("非静默开启呼吸引导应弹出提示气泡");
    assert!(
        bubble.contains("吸气") && bubble.contains("呼气"),
        "{bubble}"
    );

    // 2. 再次触发关闭：退出呼吸引导。
    let t1 = app.clock.mono();
    app.handle_debug_trigger(DebugTrigger::ToggleBreathingGuide, t1)
        .unwrap();
    assert!(!app.world.breathing_active());

    // 3. 密码框门控下触发：不启动、不弹气泡。
    let now = app.clock.mono();
    app.feed(vec![Event::PasswordFocus { focused: true, now }])
        .unwrap();
    app.handle_debug_trigger(DebugTrigger::ToggleBreathingGuide, now)
        .unwrap();
    assert!(!app.world.breathing_active());
    assert!(app.world.speech(app.clock.mono()).is_none());

    // 4. 全屏门控下触发：不启动、不弹气泡。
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
    app.handle_debug_trigger(DebugTrigger::ToggleBreathingGuide, now2)
        .unwrap();
    assert!(!app.world.breathing_active());
    assert!(app.world.speech(app.clock.mono()).is_none());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn desk_plant_trigger_toggles_waters_and_grows() {
    let dir = std::env::temp_dir().join(format!("voocat-r110-plant-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let dirs = AppDirs { home: dir.clone() };
    dirs.ensure().unwrap();

    let (mut app, _rx, _script) = app_with_window(vec![]);
    app.dirs = dirs;

    assert!(!app.world.plant_snapshot().active);
    assert_eq!(app.world.plant_snapshot().waterings, 0);

    // 1. 摆出小花盆：初始为小幼苗。
    let t0 = app.clock.mono();
    app.handle_debug_trigger(DebugTrigger::ToggleDeskPlant, t0)
        .unwrap();
    let snap = app.world.plant_snapshot();
    assert!(snap.active);
    assert_eq!(snap.stage, PlantStage::Seedling);

    // 2. 连续浇水 3 次：成长到葱郁猫草。
    for expected in 1..=3u16 {
        let t = app.clock.mono();
        app.handle_debug_trigger(DebugTrigger::WaterDeskPlant, t)
            .unwrap();
        assert_eq!(app.world.plant_snapshot().waterings, expected);
    }
    let leafy = app.world.plant_snapshot();
    assert!(leafy.active);
    assert_eq!(leafy.stage, PlantStage::Leafy);

    // 3. 收起小花盆：active 变为 false，但成长次数保留。
    let t2 = app.clock.mono();
    app.handle_debug_trigger(DebugTrigger::ToggleDeskPlant, t2)
        .unwrap();
    let hidden = app.world.plant_snapshot();
    assert!(!hidden.active);
    assert_eq!(hidden.waterings, 3);

    // 4. 密码框门控下触发浇水：静默拦截，次数不变。
    let now = app.clock.mono();
    app.feed(vec![Event::PasswordFocus { focused: true, now }])
        .unwrap();
    app.handle_debug_trigger(DebugTrigger::WaterDeskPlant, now)
        .unwrap();
    assert_eq!(app.world.plant_snapshot().waterings, 3);
    assert!(!app.world.plant_snapshot().active);

    let _ = std::fs::remove_dir_all(&dir);
}
