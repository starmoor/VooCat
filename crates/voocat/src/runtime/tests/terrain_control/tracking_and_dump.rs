//! 运行时支撑宽限期、快通道追踪、菜单门控、跳跃拒绝原因与脱敏地形导出测试。

use std::{collections::BTreeSet, sync::atomic::Ordering};

use serde_json::json;
use whisker_core::{
    behavior::Behavior,
    event::Event,
    geom::{Point, Rect},
    perceive::WindowInfo,
    time::MonoMs,
};

use super::super::{
    app, app_with_window, monitors,
    terrain::{MockTerrainPlatform, make_raw_window, place_cat_on_window},
};
use crate::runtime::{control, status};

#[test]
fn status_support_grace_period_uses_uniform_schema() {
    let (mut app, _rx) = app(monitors(), Point::new(400, 752), None);
    let win_rect = Rect::new(300, 600, 500, 300);
    let _ = control::handle(
        &mut app,
        control::parse(
            &json!({"cmd": "sim-windows", "windows": [{"id": 101, "pid": 77, "x": 300, "y": 600, "w": 500, "h": 300}]})
                .to_string(),
        )
        .unwrap(),
    );
    place_cat_on_window(&mut app, win_rect, MonoMs(500));
    let healthy = status::status(&app)["support"].clone();
    assert_eq!(healthy["lost"], false);
    assert!(healthy["y"].is_i64());
    let healthy_keys: BTreeSet<String> = healthy.as_object().unwrap().keys().cloned().collect();

    // 慢通道移除支撑窗，进入宽限期但尚未掉落。
    let _ = app.world.handle(Event::Windows(vec![]));
    assert!(app.world.support_lost());
    assert_ne!(app.world.behavior(), Behavior::Drop);

    let grace = status::status(&app)["support"].clone();
    let grace_keys: BTreeSet<String> = grace.as_object().unwrap().keys().cloned().collect();
    assert_eq!(
        grace_keys, healthy_keys,
        "宽限期与正常态 support 字段集合应一致"
    );
    assert_eq!(grace["surface"]["id"], 101);
    assert_eq!(grace["lost"], true);
    assert_eq!(grace["stable"], false);
    for field in ["seg", "y", "safe_l", "safe_r", "raw_l", "raw_r"] {
        assert!(grace[field].is_null(), "{field} should be null: {grace}");
    }
}

#[test]
fn sim_windows_clear_failure_pauses_fast_poll_until_real_snapshot_succeeds() {
    let (mut app, _rx) = app(monitors(), Point::new(400, 752), None);
    let (platform, state) = MockTerrainPlatform::new();
    let win_rect = Rect::new(300, 600, 500, 300);
    app.platform = platform;

    let _ = control::handle(
        &mut app,
        control::parse(
            &json!({"cmd": "sim-windows", "windows": [{"id": 55, "pid": 12, "x": 300, "y": 600, "w": 500, "h": 300}]})
                .to_string(),
        )
        .unwrap(),
    );
    place_cat_on_window(&mut app, win_rect, MonoMs(1000));
    assert_eq!(app.world.tracked_window(), Some(55));

    state
        .lock()
        .unwrap()
        .fail_visible
        .store(true, Ordering::Relaxed);
    let reply = control::handle(
        &mut app,
        control::parse(r#"{"cmd":"sim-windows","clear":true}"#).unwrap(),
    );
    assert_eq!(reply["ok"], true, "{reply}");
    assert_eq!(reply["refreshed"], false);
    assert!(app.windows_override.is_none());
    assert!(app.pending_real_snapshot);

    // 真实快照尚未成功前，observe 不得拿残留的假窗口 ID 55 去查平台 window_rect。
    let mut ev1 = Vec::new();
    app.last_fast_poll = None;
    app.observe(&mut ev1, MonoMs(1200));
    assert!(app.pending_real_snapshot);
    assert_eq!(
        state
            .lock()
            .unwrap()
            .window_rect_calls
            .load(Ordering::Relaxed),
        0
    );

    // 平台恢复后慢通道刷新成功，清除 pending_real_snapshot 并产出真实 Windows 快照。
    state
        .lock()
        .unwrap()
        .fail_visible
        .store(false, Ordering::Relaxed);
    let mut ev2 = Vec::new();
    app.observe(&mut ev2, MonoMs(10_000));
    assert!(!app.pending_real_snapshot);
    assert!(ev2.iter().any(|e| matches!(e, Event::Windows(_))));
}

#[test]
fn menu_gates_privacy_and_onboard_and_refresh_reports_failure() {
    let (mut app, _rx, script) = app_with_window(Vec::new());
    let (platform, state) = MockTerrainPlatform::new();
    app.platform = platform;

    state
        .lock()
        .unwrap()
        .fail_visible
        .store(true, Ordering::Relaxed);
    assert!(!app.refresh_windows_for_menu(MonoMs(500)));
    state
        .lock()
        .unwrap()
        .fail_visible
        .store(false, Ordering::Relaxed);
    assert!(app.refresh_windows_for_menu(MonoMs(600)));

    let now = app.clock.mono();
    app.feed(vec![Event::PasswordFocus { focused: true, now }])
        .unwrap();
    script.menu_choice.set(Some(crate::runtime::menu::index_of(
        crate::runtime::menu::ContextAction::ShowStatus,
    )));
    app.open_context_menu().unwrap();
    assert!(
        app.world.speech(app.clock.mono()).is_none(),
        "密码框聚焦时菜单状态气泡应静音"
    );
    app.feed(vec![Event::PasswordFocus {
        focused: false,
        now: app.clock.mono(),
    }])
    .unwrap();

    app.feed(vec![Event::OnboardStart {
        act: whisker_core::onboard::OnboardAct::Package,
        replay: true,
        name: "团子".into(),
        now: app.clock.mono(),
    }])
    .unwrap();
    script.menu_choice.set(Some(crate::runtime::menu::index_of(
        crate::runtime::menu::ContextAction::ToggleDnd,
    )));
    app.open_context_menu().unwrap();
    assert!(
        !app.settings.do_not_disturb,
        "开箱期间应忽略非核心右键调试菜单项"
    );
}

#[test]
fn fast_poll_tracks_secondary_window_in_pass_cluster() {
    let (mut app, _script) = app(monitors(), Point::new(360, 752), None);
    let mk = |id, pid, rect| WindowInfo {
        id,
        pid,
        rect,
        title: format!("W{id}"),
        app: "app.exe".into(),
        category: whisker_core::apps::Category::Other,
        minimized: false,
        fullscreen: false,
    };
    let wins = vec![
        mk(10, 100, Rect::new(500, 100, 300, 920)),
        mk(20, 200, Rect::new(820, 100, 300, 920)),
    ];
    app.windows_override = Some(wins.clone());
    app.feed(vec![Event::Windows(wins), Event::Tick { now: MonoMs(100) }])
        .unwrap();
    assert!(app.world.request_walk(1, MonoMs(120)).is_ok());
    let mut t = 120u64;
    for _ in 0..80 {
        t += 16;
        app.feed(vec![Event::Tick { now: MonoMs(t) }]).unwrap();
        if app.world.tracked_windows().len() == 2 {
            break;
        }
    }
    assert_eq!(app.world.tracked_windows().len(), 2);
    let mut ev = Vec::new();
    app.observe(&mut ev, MonoMs(t + 200));
    assert!(
        ev.iter()
            .any(|e| matches!(e, Event::WindowTracked { id: 10, .. }))
    );
    assert!(
        ev.iter()
            .any(|e| matches!(e, Event::WindowTracked { id: 20, .. }))
    );
}

#[test]
fn sim_jump_rejection_includes_structured_reason_code() {
    let (mut app, _rx) = app(monitors(), Point::new(0, 0), None);
    let no_target = control::handle(&mut app, control::Control::SimJump { target: None });
    assert_eq!(no_target["ok"], false, "{no_target}");
    assert_eq!(no_target["reason"], "no_target");
    assert_eq!(no_target["error"], "当前没有可达的跳跃目标平台");

    app.world.set_do_not_disturb(true);
    let dnd = control::handle(&mut app, control::Control::SimJump { target: None });
    assert_eq!(dnd["ok"], false, "{dnd}");
    assert_eq!(dnd["reason"], "do_not_disturb");

    app.world.set_do_not_disturb(false);
    let _ = control::handle(&mut app, control::Control::SimPassword { on: true });
    let privacy = control::handle(&mut app, control::Control::SimJump { target: None });
    assert_eq!(privacy["ok"], false, "{privacy}");
    assert_eq!(privacy["reason"], "privacy_cover");
}

#[test]
fn dump_terrain_reads_live_platform_strips_privacy_and_reports_error() {
    let (mut app, _rx) = app(monitors(), Point::new(0, 0), None);
    let (platform, state) = MockTerrainPlatform::new();
    {
        let mut s = state.lock().unwrap();
        let mut editor = make_raw_window(10, 501, Rect::new(100, 120, 800, 600));
        editor.title = "工资表 - alice@work".into();
        editor.exe_path =
            r"C:\Users\alice\AppData\Local\Programs\Microsoft VS Code\Code.exe".into();
        let mut ime = make_raw_window(11, 502, Rect::new(0, 0, 200, 40));
        ime.exe_path = r"C:\Windows\System32\ctfmon.exe".into();
        let fs = make_raw_window(12, 503, Rect::new(0, 0, 1920, 1080));
        s.raw_windows = vec![editor, ime, fs];
    }
    app.platform = platform;

    let reply = control::handle(
        &mut app,
        control::parse(r#"{"cmd":"dump-terrain"}"#).unwrap(),
    );
    assert_eq!(reply["ok"], true, "{reply}");
    assert_eq!(reply["source"], "live");
    assert_eq!(reply["truncated"], false);
    let text = reply.to_string();
    for secret in ["工资表", "alice", "AppData", "Code.exe", "ctfmon", "title"] {
        assert!(!text.contains(secret), "实时导出泄露了 {secret}: {text}");
    }
    let wins = reply["windows"].as_array().unwrap();
    assert_eq!(wins.len(), 2, "应过滤 ctfmon.exe: {reply}");
    assert_eq!(wins[0]["id"], 10);
    assert_eq!(wins[0]["category"], "工作");
    assert_eq!(wins[0]["fullscreen"], false);
    assert_eq!(wins[1]["id"], 12);
    assert_eq!(wins[1]["fullscreen"], true);

    state
        .lock()
        .unwrap()
        .fail_visible
        .store(true, Ordering::Relaxed);
    let err = control::handle(&mut app, control::Control::DumpTerrain);
    assert_eq!(err["ok"], false, "{err}");
    assert!(
        err["error"].as_str().unwrap().contains("枚举可见窗口失败"),
        "{err}"
    );
}
