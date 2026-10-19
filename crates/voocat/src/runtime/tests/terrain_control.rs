//! 运行时窗口地形控制与状态测试：`sim-windows`/`sim-jump` 解析校验、平台上限、状态字段与热重载。

use std::{collections::BTreeSet, sync::atomic::Ordering};

use serde_json::{Value, json};
use whisker_core::{
    behavior::Behavior,
    event::Event,
    geom::{Point, Rect},
    perceive::WindowInfo,
    terrain::{MAX_PLATFORMS, TrackedWindow},
    time::MonoMs,
};

use crate::{
    runtime::{control, status},
    settings::{AppSettings, save as save_settings},
};

use super::{
    app, monitors,
    terrain::{MockTerrainPlatform, make_raw_window, place_cat_on_window},
};

#[test]
fn sim_windows_parse_rejects_invalid_inputs_and_accepts_nested_rect() {
    let long_text = "a".repeat(257);
    let too_many: Vec<Value> = (1..=257)
        .map(|i| json!({"id": i, "x": 0, "y": 400, "w": 300, "h": 200}))
        .collect();
    let bad_cases = vec![
        json!({"cmd": "sim-windows", "clear": true, "windows": []}),
        json!({"cmd": "sim-windows"}),
        json!({"cmd": "sim-windows", "clear": "yes"}),
        json!({"cmd": "sim-windows", "windows": ["not-obj"]}),
        json!({"cmd": "sim-windows", "windows": [{"id": 0, "x": 0, "y": 0, "w": 10, "h": 10}]}),
        json!({"cmd": "sim-windows", "windows": [
            {"id": 1, "x": 0, "y": 0, "w": 10, "h": 10},
            {"id": 1, "x": 20, "y": 0, "w": 10, "h": 10},
        ]}),
        json!({"cmd": "sim-windows", "windows": [{"id": 1, "rect": null}]}),
        json!({"cmd": "sim-windows", "windows": [{"id": 1, "rect": [0, 0, 10, 10]}]}),
        json!({"cmd": "sim-windows", "windows": [{"id": 1, "x": 0, "y": 0, "w": 0, "h": 10}]}),
        json!({"cmd": "sim-windows", "windows": [{"id": 1, "x": 0, "y": 0, "w": 10, "h": -5}]}),
        json!({"cmd": "sim-windows", "windows": [{"id": 1, "x": 3_000_000_000_i64, "y": 0, "w": 10, "h": 10}]}),
        json!({"cmd": "sim-windows", "windows": [{"id": 1, "pid": 0, "x": 0, "y": 0, "w": 10, "h": 10}]}),
        json!({"cmd": "sim-windows", "windows": [{"id": 1, "pid": 4_294_967_296_u64, "x": 0, "y": 0, "w": 10, "h": 10}]}),
        json!({"cmd": "sim-windows", "windows": [{"id": 1, "x": 0, "y": 0, "w": 10, "h": 10, "minimized": 1}]}),
        json!({"cmd": "sim-windows", "windows": [{"id": 1, "x": 0, "y": 0, "w": 10, "h": 10, "fullscreen": "true"}]}),
        json!({"cmd": "sim-windows", "windows": [{"id": 1, "x": 0, "y": 0, "w": 10, "h": 10, "title": long_text}]}),
        json!({"cmd": "sim-windows", "windows": [{"id": 1, "x": 0, "y": 0, "w": 10, "h": 10, "title": 123}]}),
        json!({"cmd": "sim-windows", "windows": [{"id": 1, "x": 0, "y": 0, "w": 10, "h": 10, "app": long_text}]}),
        json!({"cmd": "sim-windows", "windows": too_many}),
        json!({"cmd": "sim-windows", "windows": [{"id": 1, "x": 0, "y": 0, "w": 10, "h": 10, "category": "不存在的类目"}]}),
        json!({"cmd": "sim-windows", "windows": [{"id": 1, "x": 0, "y": 0, "w": 10, "h": 10, "category": 42}]}),
        json!({"cmd": "sim-jump", "target": -1}),
    ];
    for case in bad_cases {
        let line = case.to_string();
        assert!(control::parse(&line).is_err(), "expected err for {line}");
    }

    let parsed = control::parse(
        r#"{"cmd":"sim-windows","windows":[{"id":7,"rect":{"x":10,"y":20,"w":300,"h":200},"minimized":true,"fullscreen":true}]}"#,
    )
    .unwrap();
    match parsed {
        control::Control::SimWindows {
            windows: Some(list),
        } => {
            assert_eq!(list.len(), 1);
            let w: &WindowInfo = &list[0];
            assert_eq!(w.id, 7);
            assert_eq!(w.rect, Rect::new(10, 20, 300, 200));
            assert_eq!(w.pid, 1);
            assert!(w.minimized);
            assert!(!w.fullscreen, "最小化窗口不得同时标记为 fullscreen");
        }
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn sim_windows_override_sim_jump_status_and_reload_drop() {
    let dir = std::env::temp_dir().join(format!("voocat-r9c-terrain-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let dirs = whisker_core::paths::AppDirs { home: dir.clone() };
    dirs.ensure().unwrap();

    let (mut app, _rx) = app(monitors(), Point::new(400, 752), None);
    let (platform, state) = MockTerrainPlatform::new();
    state.lock().unwrap().raw_windows =
        vec![make_raw_window(999, 9, Rect::new(100, 500, 500, 200))];
    app.platform = platform;
    app.dirs = dirs.clone();

    // 1. sim-windows 注入窗口，验证 status 输出 support/platforms/settings.window_terrain。
    let win_y = 850;
    let cmd = control::parse(
        &json!({
            "cmd": "sim-windows",
            "windows": [{"id": 55, "pid": 12, "x": 300, "y": win_y, "w": 500, "h": 180, "app": "code.exe", "title": "main.rs"}]
        })
        .to_string(),
    )
    .unwrap();
    let reply = control::handle(&mut app, cmd);
    assert_eq!(reply["ok"], true, "{reply}");
    assert_eq!(reply["count"], 1);
    assert_eq!(reply["cleared"], false);
    assert_eq!(
        state.lock().unwrap().visible_calls.load(Ordering::Relaxed),
        0
    );

    let st = status::status(&app);
    assert_eq!(st["settings"]["window_terrain"], true);
    let plats = st["platforms"].as_array().unwrap();
    assert!(
        plats
            .iter()
            .any(|p| p["surface"]["kind"] == "window_top" && p["surface"]["id"] == 55),
        "{st}"
    );
    assert!(
        plats.iter().any(|p| p["surface"]["kind"] == "work_floor"),
        "{st}"
    );

    // 2. sim-jump 指定不存在窗口返回错误，指定 55 返回 ok。
    let bad_jump = control::handle(
        &mut app,
        control::parse(r#"{"cmd":"sim-jump","target":777}"#).unwrap(),
    );
    assert_eq!(bad_jump["ok"], false, "{bad_jump}");

    let ok_jump = control::handle(
        &mut app,
        control::parse(r#"{"cmd":"sim-jump","target":55}"#).unwrap(),
    );
    assert_eq!(ok_jump["ok"], true, "{ok_jump}");
    assert_eq!(ok_jump["target_window"], 55);
    assert_eq!(ok_jump["kind"], "up");

    // 3. 放猫站到 55 号窗顶，验证快通道读 windows_override 而非平台 window_rect。
    let win_rect = Rect::new(300, win_y, 500, 180);
    place_cat_on_window(&mut app, win_rect, MonoMs(2000));
    assert_eq!(app.world.tracked_window(), Some(55));
    let mut ev = Vec::new();
    app.last_fast_poll = None;
    app.observe(&mut ev, MonoMs(2500));
    assert!(
        ev.iter().any(|e| matches!(
            e,
            Event::WindowTracked {
                id: 55,
                state: Some(TrackedWindow { pid: 12, .. }),
                ..
            }
        )),
        "{ev:?}"
    );
    assert_eq!(
        state
            .lock()
            .unwrap()
            .window_rect_calls
            .load(Ordering::Relaxed),
        0
    );

    let st_on_win = status::status(&app);
    assert_eq!(st_on_win["support"]["surface"]["kind"], "window_top");
    assert_eq!(st_on_win["support"]["surface"]["id"], 55);
    assert_eq!(st_on_win["support"]["lost"], false);

    // 4. reload-settings 关闭 window_terrain：窗顶猫转入 Drop、停止跟踪且 support 为 null。
    save_settings(
        &dirs,
        &AppSettings {
            window_terrain: false,
            ..AppSettings::default()
        },
    )
    .unwrap();
    let reload = control::handle(
        &mut app,
        control::parse(r#"{"cmd":"reload-settings"}"#).unwrap(),
    );
    assert_eq!(reload["ok"], true, "{reload}");
    assert_eq!(reload["window_terrain"], false);
    assert_eq!(app.world.tracked_window(), None);
    assert_eq!(app.world.behavior(), Behavior::Drop);
    assert!(status::status(&app)["support"].is_null());

    // 5. 重新开启并 sim-windows clear（Ok）：恢复 999 号窗、refreshed=true、不触发紧随的重复枚举。
    save_settings(
        &dirs,
        &AppSettings {
            window_terrain: true,
            ..AppSettings::default()
        },
    )
    .unwrap();
    let _ = control::handle(
        &mut app,
        control::parse(r#"{"cmd":"reload-settings"}"#).unwrap(),
    );
    assert!(app.focus_dirty);
    app.focus_dirty = false;
    let clear = control::handle(
        &mut app,
        control::parse(r#"{"cmd":"sim-windows","clear":true}"#).unwrap(),
    );
    assert_eq!(clear["ok"], true, "{clear}");
    assert_eq!(clear["cleared"], true);
    assert_eq!(clear["refreshed"], true);
    assert!(!app.focus_dirty);
    let calls_after_clear = state.lock().unwrap().visible_calls.load(Ordering::Relaxed);
    let mut after_ev = Vec::new();
    let snap_mono = app.last_snapshot;
    app.observe(&mut after_ev, snap_mono);
    assert_eq!(
        state.lock().unwrap().visible_calls.load(Ordering::Relaxed),
        calls_after_clear
    );
    let st_after = status::status(&app);
    assert!(
        st_after["platforms"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["surface"]["id"] == 999),
        "{st_after}"
    );

    // 6. sim-windows clear 在平台枚举失败时返回 refreshed=false 并置位 focus_dirty。
    state
        .lock()
        .unwrap()
        .fail_visible
        .store(true, Ordering::Relaxed);
    app.focus_dirty = false;
    let clear_err = control::handle(
        &mut app,
        control::parse(r#"{"cmd":"sim-windows","clear":true}"#).unwrap(),
    );
    assert_eq!(clear_err["ok"], true, "{clear_err}");
    assert_eq!(clear_err["cleared"], true);
    assert_eq!(clear_err["refreshed"], false);
    assert!(app.focus_dirty);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn sim_windows_caps_platforms_at_64_and_sim_jump_auto_and_floor() {
    let (mut app, _rx) = app(monitors(), Point::new(400, 752), None);
    let many: Vec<Value> = (0..65usize)
        .map(|i| {
            let x = (i % 9) as i32 * 200 + 20;
            let y = 280 + (i / 9) as i32 * 60;
            json!({"id": i + 1, "x": x, "y": y, "w": 180, "h": 20})
        })
        .collect();
    let reply = control::handle(
        &mut app,
        control::parse(&json!({"cmd": "sim-windows", "windows": many}).to_string()).unwrap(),
    );
    assert_eq!(reply["ok"], true, "{reply}");
    assert_eq!(reply["count"], 65);
    let plats = status::status(&app)["platforms"].as_array().unwrap().len();
    assert_eq!(plats, MAX_PLATFORMS);

    // 单窗可达时 sim-jump 自动挑选目标，上窗后 target=0 跳回地面。
    let win_rect = Rect::new(300, 850, 500, 180);
    let _ = control::handle(
        &mut app,
        control::parse(
            &json!({"cmd": "sim-windows", "windows": [{"id": 55, "pid": 12, "x": 300, "y": 850, "w": 500, "h": 180}]})
                .to_string(),
        )
        .unwrap(),
    );
    let auto = control::handle(&mut app, control::parse(r#"{"cmd":"sim-jump"}"#).unwrap());
    assert_eq!(auto["ok"], true, "{auto}");
    assert_eq!(auto["target_window"], 55);

    place_cat_on_window(&mut app, win_rect, MonoMs(1000));
    let down = control::handle(
        &mut app,
        control::parse(r#"{"cmd":"sim-jump","target":0}"#).unwrap(),
    );
    assert_eq!(down["ok"], true, "{down}");
    assert!(down["target_window"].is_null());
    assert_eq!(down["target_label"], "work_floor:0");
    assert_eq!(down["kind"], "down");
    assert_eq!(down["hops"], 1);
    assert!(down["land_x"].as_i64().unwrap() <= 266 || down["land_x"].as_i64().unwrap() >= 834);

    // 阶梯双窗时 sim-jump 指定高窗应返回 hops == 2。
    let (mut app2, _rx2) = super::app(monitors(), Point::new(120, 752), None);
    let _ = control::handle(
        &mut app2,
        control::parse(
            &json!({
                "cmd": "sim-windows",
                "windows": [
                    {"id": 62, "pid": 12, "x": 600, "y": 560, "w": 300, "h": 460},
                    {"id": 61, "pid": 12, "x": 300, "y": 800, "w": 260, "h": 220}
                ]
            })
            .to_string(),
        )
        .unwrap(),
    );
    let multi = control::handle(
        &mut app2,
        control::parse(r#"{"cmd":"sim-jump","target":62}"#).unwrap(),
    );
    assert_eq!(multi["ok"], true, "{multi}");
    assert_eq!(multi["hops"], 2, "{multi}");
    assert_eq!(multi["target_window"], 62);
    assert_eq!(multi["first_land_y"], 800);
    assert_eq!(multi["land_y"], 560);
}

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
    let (mut app, _rx, script) = super::app_with_window(Vec::new());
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
