//! 右键菜单「放置/收回小猫窝」「踩踩屏幕」与伴随白噪音运行期同步、静默门控单测（R103）。

use whisker_core::{apps::Category, event::WeatherKind, geom::Rect, perceive::WindowInfo};
use whisker_platform::sound::{AmbientPlayerEvent, AmbientSoundKind, RecordingAmbientPlayer};

use crate::settings::AmbientSoundSetting;

use super::*;

#[test]
fn context_menu_toggles_nest_and_triggers_pawprints_with_privacy_gates() {
    let (mut app, _rx, script) = app_with_window(vec![]);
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

    // 1. 初始未放置小猫窝，点击「放置小猫窝」后应落位并切出「收回小猫窝」标签与气泡反馈。
    assert!(!app.world.nest_status().placed);
    pick_action(&mut app, menu::ContextAction::ToggleNest);
    assert!(app.world.nest_status().placed, "菜单触发后应成功放置小猫窝");
    let place_msg = app
        .world
        .speech(app.clock.mono())
        .expect("放置小猫窝应弹出轻反馈气泡")
        .to_string();
    assert!(
        place_msg.contains("小猫窝"),
        "放置气泡文案异常：{place_msg}"
    );

    let after_place_items = menu::build_context_menu(
        &app.settings,
        &app.world.pomodoro_status(app.clock.mono()),
        menu::CompanionMenuState::from_world(&app.world),
    );
    assert!(after_place_items.iter().any(|(label, act)| {
        label == "收回小猫窝" && *act == Some(menu::ContextAction::ToggleNest)
    }));

    // 2. 再次点击「收回小猫窝」后应移除猫窝并给出收起气泡。
    pick_action(&mut app, menu::ContextAction::ToggleNest);
    assert!(!app.world.nest_status().placed, "再次点击应收回小猫窝");
    let remove_msg = app
        .world
        .speech(app.clock.mono())
        .expect("收回小猫窝应弹出轻反馈气泡")
        .to_string();
    assert!(
        remove_msg.contains("收起"),
        "收回气泡文案异常：{remove_msg}"
    );

    // 3. 点击「踩踩屏幕」后应触发足印演出并累加触发次数。
    let before = app.world.pawprints_trigger_count();
    pick_action(&mut app, menu::ContextAction::TriggerPawprints);
    let now = app.clock.mono();
    assert_eq!(app.world.pawprints_trigger_count(), before + 1);
    assert!(app.world.pawprints_visual_state(now).active);
    let paw_msg = app
        .world
        .speech(now)
        .expect("踩踩屏幕应弹出轻反馈气泡")
        .to_string();
    assert!(
        paw_msg.contains("梅花印"),
        "踩踩屏幕气泡文案异常：{paw_msg}"
    );

    // 4. 密码框隐私门控下触发「放置小猫窝」与「踩踩屏幕」不得弹出任何气泡，且足印不生效。
    app.feed(vec![Event::PasswordFocus { focused: true, now }])
        .unwrap();
    let count_before_pw = app.world.pawprints_trigger_count();
    pick_action(&mut app, menu::ContextAction::ToggleNest);
    assert!(!app.world.nest_status().placed);
    assert!(
        app.world.speech(app.clock.mono()).is_none(),
        "密码框聚焦期间不得展示小猫窝气泡"
    );
    pick_action(&mut app, menu::ContextAction::TriggerPawprints);
    assert_eq!(app.world.pawprints_trigger_count(), count_before_pw);
    assert!(
        app.world.speech(app.clock.mono()).is_none(),
        "密码框聚焦期间不得展示踩踩屏幕气泡"
    );
}

#[test]
fn runtime_ambient_audio_syncs_auto_weather_and_stops_on_silent_gates() {
    let (mut app, _rx, _script) = app_with_window(vec![]);
    app.settings.muted = false;
    app.settings.volume = 80;
    app.settings.do_not_disturb = false;
    app.settings.ambient_sound = AmbientSoundSetting::Auto;
    let now = app.clock.mono();

    let mut ctrl = driver::AmbientAudioController::new(RecordingAmbientPlayer::default());

    // Auto + Rain -> Rain；同目标声景重复同步完全去重。
    app.feed(vec![Event::Weather(WeatherKind::Rain)]).unwrap();
    assert_eq!(app.active_ambient_sound(), AmbientSoundKind::Rain);
    assert!(ctrl.sync(app.active_ambient_sound()));
    assert!(
        !ctrl.sync(app.active_ambient_sound()),
        "同目标声景重复同步应去重"
    );

    // 切到 Sunbeam -> Sunbeam。
    app.feed(vec![Event::Weather(WeatherKind::Sunbeam)])
        .unwrap();
    assert_eq!(app.active_ambient_sound(), AmbientSoundKind::Sunbeam);
    assert!(
        ctrl.sync(app.active_ambient_sound()),
        "天气切换后应触发增量切歌"
    );

    // 静音立即切回 Off 并停播。
    app.settings.muted = true;
    assert_eq!(app.active_ambient_sound(), AmbientSoundKind::Off);
    assert!(ctrl.sync(app.active_ambient_sound()), "静音应立即停播");
    app.settings.muted = false;
    assert!(ctrl.sync(app.active_ambient_sound()), "取消静音应恢复播放");

    // 全屏立即停播。
    app.feed(vec![Event::Windows(vec![WindowInfo {
        id: 1,
        pid: 100,
        rect: Rect::new(0, 0, 1920, 1080),
        title: "Fullscreen".into(),
        app: "game.exe".into(),
        category: Category::Other,
        minimized: false,
        fullscreen: true,
    }])])
    .unwrap();
    assert_eq!(app.active_ambient_sound(), AmbientSoundKind::Off);
    assert!(
        ctrl.sync(app.active_ambient_sound()),
        "全屏应用激活时应立即停播"
    );

    // 退出全屏恢复后，密码框聚焦再次立刻停播。
    app.feed(vec![Event::Windows(vec![])]).unwrap();
    assert_eq!(app.active_ambient_sound(), AmbientSoundKind::Sunbeam);
    assert!(ctrl.sync(app.active_ambient_sound()));

    app.feed(vec![Event::PasswordFocus { focused: true, now }])
        .unwrap();
    assert_eq!(app.active_ambient_sound(), AmbientSoundKind::Off);
    assert!(
        ctrl.sync(app.active_ambient_sound()),
        "密码框聚焦时应立即停播"
    );

    let events = ctrl.player().events();
    assert_eq!(events.len(), 7);
    assert!(matches!(
        events[0],
        AmbientPlayerEvent::Play {
            kind: AmbientSoundKind::Rain,
            ..
        }
    ));
    assert!(matches!(
        events[1],
        AmbientPlayerEvent::Play {
            kind: AmbientSoundKind::Sunbeam,
            ..
        }
    ));
    assert_eq!(events[2], AmbientPlayerEvent::Stop);
    assert!(matches!(
        events[3],
        AmbientPlayerEvent::Play {
            kind: AmbientSoundKind::Sunbeam,
            ..
        }
    ));
    assert_eq!(events[4], AmbientPlayerEvent::Stop);
    assert!(matches!(
        events[5],
        AmbientPlayerEvent::Play {
            kind: AmbientSoundKind::Sunbeam,
            ..
        }
    ));
    assert_eq!(events[6], AmbientPlayerEvent::Stop);

    // 顺带验证运行期全局桥接调用安全无 panic。
    let _ = app.sync_ambient_audio();
    app.stop_ambient_audio();
}
