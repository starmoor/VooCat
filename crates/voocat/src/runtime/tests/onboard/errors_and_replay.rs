//! 首次开箱第四幕错误矩阵与菜单重播不覆盖已有配置测试。

use std::path::PathBuf;

use whisker_core::{geom::Point, onboard::OnboardAct, world::MENU_REPLAY_ONBOARD};
use whisker_platform::surface::UiEvent;

use super::super::{app, app_with_window, monitors};
use super::{scratch, send_cmd, spawn_mock_llm, wait_ping};

#[test]
fn act4_error_matrix_and_keep_behavior_match_spec() {
    let dirs = scratch("act4-errors");
    let (mut app, rx) = app(monitors(), Point::new(0, 0), None);
    app.dirs = dirs.clone();
    let mut last_tick = None;
    let llm_path: PathBuf = dirs.config_dir().join("llm.toml");

    send_cmd(&mut app, r#"{"cmd":"sim-onboard","act":"call"}"#);

    // 401 -> 暗号不对，不写 llm.toml。
    let u401 = spawn_mock_llm("401 Unauthorized", "application/json", "{}");
    send_cmd(
        &mut app,
        &serde_json::json!({
            "cmd": "sim-call", "planet": "custom", "key": "sk-bad",
            "base_url": u401, "model": "m"
        })
        .to_string(),
    );
    wait_ping(&mut app, &rx, &mut last_tick);
    assert_eq!(
        app.world.speech(app.clock.mono()),
        Some("喵星不认这个暗号，key 再看看")
    );
    assert!(!llm_path.exists());

    // 500 -> 暂时占线，不写 llm.toml。
    let u500 = spawn_mock_llm("500 Internal Server Error", "application/json", "{}");
    send_cmd(
        &mut app,
        &serde_json::json!({
            "cmd": "sim-call", "planet": "custom", "key": "sk-500",
            "base_url": u500, "model": "m"
        })
        .to_string(),
    );
    wait_ping(&mut app, &rx, &mut last_tick);
    assert_eq!(app.world.speech(app.clock.mono()), Some("喵星回了个怪声音"));
    assert!(!llm_path.exists());

    // 200 空流 -> 对面不说话，不写 llm.toml。
    let u_empty = spawn_mock_llm("200 OK", "text/event-stream", "data: [DONE]\n\n");
    send_cmd(
        &mut app,
        &serde_json::json!({
            "cmd": "sim-call", "planet": "custom", "key": "sk-empty",
            "base_url": u_empty, "model": "m"
        })
        .to_string(),
    );
    wait_ping(&mut app, &rx, &mut last_tick);
    assert_eq!(
        app.world.speech(app.clock.mono()),
        Some("接通了但对面不说话，模型名再看看")
    );
    assert!(!llm_path.exists());

    // 429 -> 欠费，暂不写 llm.toml，进入 ask_keep；点「先留着」才写入。
    let u429 = spawn_mock_llm("429 Too Many Requests", "application/json", "{}");
    send_cmd(
        &mut app,
        &serde_json::json!({
            "cmd": "sim-call", "planet": "custom", "key": "sk-keep-me",
            "base_url": u429, "model": "m"
        })
        .to_string(),
    );
    wait_ping(&mut app, &rx, &mut last_tick);
    assert_eq!(app.world.speech(app.clock.mono()), Some("喵星电话卡欠费了"));
    assert!(!llm_path.exists());
    assert!(app.world.onboard_ui().unwrap().call_ask_keep);

    let keep = send_cmd(&mut app, r#"{"cmd":"sim-call","keep":true}"#);
    assert_eq!(keep["ok"], true);
    assert_eq!(keep["speech"], "等充上话费再叫你");
    assert!(llm_path.exists());
    let loaded = crate::llm_config::load(&dirs).unwrap().unwrap();
    assert_eq!(loaded.provider.api_key, "sk-keep-me");

    let _ = std::fs::remove_dir_all(&dirs.home);
}

#[test]
fn replay_from_menu_never_overwrites_existing_configs() {
    let dirs = scratch("replay");
    crate::onboard::save_name(&dirs, "原名").unwrap();
    let orig_call = crate::onboard::Call {
        planet: crate::onboard::Planet::Glm,
        key: "sk-original".into(),
        base_url: String::new(),
        model: String::new(),
    };
    crate::onboard::save_llm(&dirs, &orig_call).unwrap();
    let orig_progress = crate::onboard::Progress {
        calmed: true,
        named: true,
        called: true,
        done: true,
    };
    orig_progress.save(&dirs).unwrap();

    let (mut app, rx, script) = app_with_window(vec![UiEvent::RightUp { x: 80, y: 180 }]);
    app.dirs = dirs.clone();
    app.persona.name = "原名".into();
    script.menu_choice.set(Some(crate::runtime::menu::index_of(
        crate::runtime::menu::ContextAction::Core(MENU_REPLAY_ONBOARD),
    )));
    let mut last_tick = None;
    app.step(&rx, &mut last_tick).unwrap();
    assert_eq!(app.world.onboard_act(), Some(OnboardAct::Package));

    // 跳到第三幕改名，不应覆盖 persona.toml。
    send_cmd(&mut app, r#"{"cmd":"sim-onboard","act":"nameplate"}"#);
    send_cmd(
        &mut app,
        r#"{"cmd":"sim-text","text":"临时名","confirm":true}"#,
    );
    let persona_text = std::fs::read_to_string(dirs.config_dir().join("persona.toml")).unwrap();
    assert!(persona_text.contains("原名"), "{persona_text}");
    assert!(!persona_text.contains("临时名"), "{persona_text}");

    // 跳到第四幕探活通过，不应覆盖 llm.toml。
    send_cmd(&mut app, r#"{"cmd":"sim-onboard","act":"call"}"#);
    let sse = "data: {\"choices\":[{\"delta\":{\"content\":\"ok\"}}]}\n\ndata: [DONE]\n\n";
    let base_url = spawn_mock_llm("200 OK", "text/event-stream", sse);
    send_cmd(
        &mut app,
        &serde_json::json!({
            "cmd": "sim-call", "planet": "custom", "key": "sk-replay",
            "base_url": base_url, "model": "m"
        })
        .to_string(),
    );
    wait_ping(&mut app, &rx, &mut last_tick);
    let loaded = crate::llm_config::load(&dirs).unwrap().unwrap();
    assert_eq!(loaded.provider.api_key, "sk-original");
    assert_eq!(crate::onboard::Progress::load(&dirs), orig_progress);

    let _ = std::fs::remove_dir_all(&dirs.home);
}
