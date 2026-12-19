//! 模拟跳跃结构化拒绝原因码与实时脱敏地形导出测试。

use std::sync::atomic::Ordering;

use whisker_core::geom::{Point, Rect};

use super::{MockTerrainPlatform, app, control, make_raw_window, monitors};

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
