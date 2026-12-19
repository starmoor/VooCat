//! 首次开箱运行时集成测试：用本地假 HTTP 服务与控制命令跑通五幕、错误表、续跑与重播。
//! 子模块导航：第四幕错误矩阵与重播保护 `errors_and_replay`、第四幕模型拉取与第一幕便签条交互测试 `models_and_note`。

use std::{
    io::{Read, Write},
    net::TcpListener,
    sync::mpsc::Receiver,
    thread,
    time::Duration,
};

use whisker_core::{geom::Point, paths::AppDirs, time::MonoMs};

use super::{App, ControlRequest, app, control, monitors, status};

mod errors_and_replay;
mod models_and_note;

fn scratch(tag: &str) -> AppDirs {
    let dir = std::env::temp_dir().join(format!("voocat-onboard-rt-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let dirs = AppDirs { home: dir };
    dirs.ensure().unwrap();
    dirs
}

/// 在本地回环地址起一个只回一次 HTTP 响应的模拟服务端，返回它的基础地址。
fn spawn_mock_llm(
    status_line: &'static str,
    content_type: &'static str,
    body: &'static str,
) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
            let mut buf = [0u8; 4096];
            let _ = stream.read(&mut buf);
            let resp = format!(
                "HTTP/1.1 {status_line}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(resp.as_bytes());
            let _ = stream.flush();
        }
    });
    format!("{}://{addr}/v1", "http")
}

/// 推进运行时若干毫秒（按 100ms 步长，匹配状态机单拍上限）。
fn advance(app: &mut App, rx: &Receiver<ControlRequest>, last_tick: &mut Option<MonoMs>, ms: u64) {
    let mut left = ms;
    while left > 0 {
        let step = left.min(100);
        left -= step;
        app.clock = app.clock.clone().aged(MonoMs(step));
        app.step(rx, last_tick).unwrap();
    }
}

/// 等待后台 worker 完成探活并让主循环消费掉结果。
fn wait_ping(app: &mut App, rx: &Receiver<ControlRequest>, last_tick: &mut Option<MonoMs>) {
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while std::time::Instant::now() < deadline {
        app.clock = app.clock.clone().aged(MonoMs(50));
        app.step(rx, last_tick).unwrap();
        if let Some(ui) = app.world.onboard_ui()
            && !ui.call_busy
        {
            return;
        }
        thread::sleep(Duration::from_millis(10));
    }
    panic!("等待后台探活超时");
}

fn send_cmd(app: &mut App, line: &str) -> serde_json::Value {
    let cmd = control::parse(line).unwrap();
    control::handle(app, cmd)
}

#[test]
fn full_five_act_flow_writes_persona_llm_and_progress() {
    let dirs = scratch("full");
    let (mut app, rx) = app(monitors(), Point::new(0, 0), None);
    app.dirs = dirs.clone();
    let mut last_tick = None;

    // 1. 启动开箱第一幕：包裹落地。
    let r = send_cmd(&mut app, r#"{"cmd":"sim-onboard","act":"package"}"#);
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(status::status(&app)["onboard"], "package");

    // 2. 走完第一幕（包裹落地后点击开箱并窜出）-> 第二幕逃跑（光标在左侧，猫逃往右下角）。
    app.cursor_override = Some((Point::new(100, 500), MonoMs(u64::MAX)));
    advance(&mut app, &rx, &mut last_tick, 1200);
    assert_eq!(status::status(&app)["onboard"], "package");
    app.world
        .handle(whisker_core::event::Event::DragStart { pos: app.world.pos });
    advance(&mut app, &rx, &mut last_tick, 2600);
    assert_eq!(status::status(&app)["onboard"], "flee");

    // 逃到角落发抖，说「别、别过来……」。
    advance(&mut app, &rx, &mut last_tick, 1700);
    assert_eq!(app.world.speech(app.clock.mono()), Some("别、别过来……"));

    // 3. 光标追逐猫直到跑累停下安抚 -> 走回箱边 -> 第三幕铭牌。
    for _ in 0..80 {
        let near = Point::new(app.world.pos.x + 96, app.world.pos.y + 180);
        app.cursor_override = Some((near, MonoMs(u64::MAX)));
        advance(&mut app, &rx, &mut last_tick, 100);
        if status::status(&app)["onboard"] == "calm" {
            break;
        }
    }
    assert_eq!(status::status(&app)["onboard"], "calm");
    advance(&mut app, &rx, &mut last_tick, 3200);
    assert_eq!(status::status(&app)["onboard"], "nameplate");
    assert!(crate::onboard::Progress::load(&dirs).calmed);

    // 非法超长名字被拦截，不写 persona.toml。
    let bad = send_cmd(
        &mut app,
        r#"{"cmd":"sim-text","text":"一二三四五六七八九","confirm":true}"#,
    );
    assert_eq!(bad["ok"], true);
    assert_eq!(bad["speech"], "铭牌刻不下了");
    assert!(!dirs.config_dir().join("persona.toml").exists());

    // 合法名字确认，落盘 persona.toml 并进入第四幕。
    let ok_name = send_cmd(
        &mut app,
        r#"{"cmd":"sim-text","text":"小橘","confirm":true}"#,
    );
    assert_eq!(ok_name["ok"], true);
    assert_eq!(ok_name["speech"], "小橘……是我吗？");
    assert!(dirs.config_dir().join("persona.toml").exists());
    assert_eq!(app.persona.name, "小橘");
    advance(&mut app, &rx, &mut last_tick, 1800);
    assert_eq!(status::status(&app)["onboard"], "call");

    // 4. 第四幕：用本地模拟 HTTP 服务返回 200 SSE 通过探活。
    let sse = "data: {\"choices\":[{\"delta\":{\"content\":\"喵\"}}]}\n\ndata: [DONE]\n\n";
    let base_url = spawn_mock_llm("200 OK", "text/event-stream", sse);
    let call_cmd = serde_json::json!({
        "cmd": "sim-call",
        "planet": "custom",
        "key": "sk-local-ok",
        "base_url": base_url,
        "model": "mock-cat",
    })
    .to_string();
    let r = send_cmd(&mut app, &call_cmd);
    assert_eq!(r["ok"], true, "{r}");
    wait_ping(&mut app, &rx, &mut last_tick);
    assert_eq!(
        app.world.speech(app.clock.mono()),
        Some("喵星说：欢迎回家，小橘！")
    );
    assert!(dirs.config_dir().join("llm.toml").exists());
    assert!(app.brain.is_some(), "探活通过后应热重载启用大模型");

    // 5. 第五幕落户并结束开箱。
    advance(&mut app, &rx, &mut last_tick, 2200);
    assert_eq!(status::status(&app)["onboard"], "settle");
    advance(&mut app, &rx, &mut last_tick, 5500);
    assert_eq!(status::status(&app)["onboard"], serde_json::Value::Null);
    let progress = crate::onboard::Progress::load(&dirs);
    assert!(progress.calmed && progress.named && progress.called && progress.done);

    let _ = std::fs::remove_dir_all(&dirs.home);
}
