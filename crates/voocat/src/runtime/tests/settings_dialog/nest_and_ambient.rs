//! 调试面板「小猫窝」「踩屏幕」、伴随白噪音音量同步与番茄钟自动联动单测（R103 / R104 / R112）。

use whisker_core::{
    apps::Category,
    event::WeatherKind,
    geom::Rect,
    perceive::WindowInfo,
    pomodoro::{PomodoroCommand, PomodoroConfig},
};
use whisker_platform::{
    debug::DebugTrigger,
    sound::{AmbientPlayerEvent, AmbientSoundKind, RecordingAmbientPlayer},
};

use crate::settings::AmbientSoundSetting;

use super::*;

#[test]
fn debug_trigger_toggles_nest_and_triggers_pawprints_with_privacy_gates() {
    let (mut app, _rx, _script) = app_with_window(vec![]);

    // 1. 初始未放置小猫窝，触发 ToggleNest 后应落位并给出气泡反馈。
    assert!(!app.world.nest_status().placed);
    let now0 = app.clock.mono();
    app.handle_debug_trigger(DebugTrigger::ToggleNest, now0)
        .unwrap();
    assert!(app.world.nest_status().placed, "触发后应成功放置小猫窝");
    let place_msg = app
        .world
        .speech(app.clock.mono())
        .expect("放置小猫窝应弹出轻反馈气泡")
        .to_string();
    assert!(
        place_msg.contains("小猫窝"),
        "放置气泡文案异常：{place_msg}"
    );

    // 2. 再次触发 ToggleNest 后应移除猫窝并给出收起气泡。
    let now1 = app.clock.mono();
    app.handle_debug_trigger(DebugTrigger::ToggleNest, now1)
        .unwrap();
    assert!(!app.world.nest_status().placed, "再次触发应收回小猫窝");
    let remove_msg = app
        .world
        .speech(app.clock.mono())
        .expect("收回小猫窝应弹出轻反馈气泡")
        .to_string();
    assert!(
        remove_msg.contains("收起"),
        "收回气泡文案异常：{remove_msg}"
    );

    // 3. 触发 TriggerPawprints 后应触发足印演出并累加触发次数。
    let before = app.world.pawprints_trigger_count();
    let now2 = app.clock.mono();
    app.handle_debug_trigger(DebugTrigger::TriggerPawprints, now2)
        .unwrap();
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

    // 4. 密码框隐私门控下触发「小猫窝」与「踩屏幕」不得弹出任何气泡，且足印不生效。
    app.feed(vec![Event::PasswordFocus { focused: true, now }])
        .unwrap();
    let count_before_pw = app.world.pawprints_trigger_count();
    app.handle_debug_trigger(DebugTrigger::ToggleNest, now)
        .unwrap();
    assert!(!app.world.nest_status().placed);
    assert!(
        app.world.speech(app.clock.mono()).is_none(),
        "密码框聚焦期间不得展示小猫窝气泡"
    );
    app.handle_debug_trigger(DebugTrigger::TriggerPawprints, now)
        .unwrap();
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
    app.settings.ambient_volume = 60;
    app.settings.do_not_disturb = false;
    app.settings.ambient_sound = AmbientSoundSetting::Auto;
    let now = app.clock.mono();

    let mut ctrl = driver::AmbientAudioController::new(RecordingAmbientPlayer::default());

    // Auto + Rain -> Rain；同目标声景与音量重复同步完全去重。
    app.feed(vec![Event::Weather(WeatherKind::Rain)]).unwrap();
    assert_eq!(app.active_ambient_sound(), AmbientSoundKind::Rain);
    assert!(ctrl.sync(app.active_ambient_sound(), app.effective_ambient_volume()));
    assert!(
        !ctrl.sync(app.active_ambient_sound(), app.effective_ambient_volume()),
        "同目标声景与音量重复同步应去重"
    );

    // 切到 Sunbeam -> Sunbeam。
    app.feed(vec![Event::Weather(WeatherKind::Sunbeam)])
        .unwrap();
    assert_eq!(app.active_ambient_sound(), AmbientSoundKind::Sunbeam);
    assert!(
        ctrl.sync(app.active_ambient_sound(), app.effective_ambient_volume()),
        "天气切换后应触发增量切歌"
    );

    // 静音立即切回 Off 并停播。
    app.settings.muted = true;
    assert_eq!(app.active_ambient_sound(), AmbientSoundKind::Off);
    assert!(
        ctrl.sync(app.active_ambient_sound(), app.effective_ambient_volume()),
        "静音应立即停播"
    );
    app.settings.muted = false;
    assert!(
        ctrl.sync(app.active_ambient_sound(), app.effective_ambient_volume()),
        "取消静音应恢复播放"
    );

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
        ctrl.sync(app.active_ambient_sound(), app.effective_ambient_volume()),
        "全屏应用激活时应立即停播"
    );

    // 退出全屏恢复后，密码框聚焦再次立刻停播。
    app.feed(vec![Event::Windows(vec![])]).unwrap();
    assert_eq!(app.active_ambient_sound(), AmbientSoundKind::Sunbeam);
    assert!(ctrl.sync(app.active_ambient_sound(), app.effective_ambient_volume()));

    app.feed(vec![Event::PasswordFocus { focused: true, now }])
        .unwrap();
    assert_eq!(app.active_ambient_sound(), AmbientSoundKind::Off);
    assert!(
        ctrl.sync(app.active_ambient_sound(), app.effective_ambient_volume()),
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

    let _ = app.sync_ambient_audio();
    app.stop_ambient_audio();
}

#[test]
fn pomodoro_auto_ambient_and_volume_settings_sync() {
    let dir = std::env::temp_dir().join(format!("voocat-r104-menu-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let dirs = AppDirs { home: dir.clone() };
    dirs.ensure().unwrap();

    let (mut app, _rx, _script) = app_with_window(vec![]);
    app.dirs = dirs;
    app.settings.muted = false;
    app.settings.volume = 100;
    app.settings.ambient_volume = 60;
    app.settings.ambient_sound = AmbientSoundSetting::Off;
    app.settings.ambient_follow_pomodoro = true;
    assert_eq!(app.active_ambient_sound(), AmbientSoundKind::Off);

    let mut ctrl = driver::AmbientAudioController::new(RecordingAmbientPlayer::default());
    let now = app.clock.mono();
    app.world.note_mono(now);
    app.feed(vec![Event::Pomodoro(PomodoroCommand::Start(
        PomodoroConfig::new(25, 5),
    ))])
    .unwrap();
    assert_eq!(app.active_ambient_sound(), AmbientSoundKind::Purr);
    assert!(ctrl.sync(app.active_ambient_sound(), app.effective_ambient_volume()));

    // 专注期间调整音量应触发重同步。
    app.settings.ambient_volume = 85;
    assert!(ctrl.sync(app.active_ambient_sound(), app.effective_ambient_volume()));

    // 跳过至休息期立刻停播。
    app.feed(vec![Event::Pomodoro(PomodoroCommand::Skip)])
        .unwrap();
    assert_eq!(app.active_ambient_sound(), AmbientSoundKind::Off);
    assert!(ctrl.sync(app.active_ambient_sound(), app.effective_ambient_volume()));

    // 切回专注期并设置 Rain，应按 Rain 发声；静音仍严格停播。
    app.settings.ambient_sound = AmbientSoundSetting::Rain;
    app.feed(vec![Event::Pomodoro(PomodoroCommand::Skip)])
        .unwrap();
    assert_eq!(app.active_ambient_sound(), AmbientSoundKind::Rain);
    assert!(ctrl.sync(app.active_ambient_sound(), app.effective_ambient_volume()));

    app.settings.muted = true;
    assert_eq!(app.active_ambient_sound(), AmbientSoundKind::Off);
    assert!(ctrl.sync(app.active_ambient_sound(), app.effective_ambient_volume()));

    app.settings.muted = false;
    app.feed(vec![Event::Pomodoro(PomodoroCommand::Stop)])
        .unwrap();
    assert_eq!(app.active_ambient_sound(), AmbientSoundKind::Off);
    app.stop_ambient_audio();
    let _ = std::fs::remove_dir_all(&dir);
}
