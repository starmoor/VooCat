//! 首次开箱运行时集成测试：用本地假 HTTP 服务与控制命令跑通五幕、错误表、续跑与重播。

use std::{
    io::{Read, Write},
    net::TcpListener,
    path::PathBuf,
    sync::mpsc::Receiver,
    thread,
    time::Duration,
};

use whisker_core::{
    geom::Point, onboard::OnboardAct, paths::AppDirs, time::MonoMs, world::MENU_REPLAY_ONBOARD,
};
use whisker_platform::surface::UiEvent;

use super::{App, ControlRequest, app, app_with_window, control, monitors, status};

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

#[test]
fn act4_models_fetch_runs_async_dedups_and_drops_stale_results() {
    let dirs = scratch("act4-models");
    let (mut app, rx) = app(monitors(), Point::new(0, 0), None);
    app.dirs = dirs.clone();
    let mut last_tick = None;
    send_cmd(&mut app, r#"{"cmd":"sim-onboard","act":"call"}"#);

    // 缺少密钥或自定义地址时立即给出中文提示，不发起后台请求。
    app.start_onboard_models_fetch("deepseek", "  ", "");
    assert!(!app.onboard_models.loading);
    assert!(app.onboard_models.hint.contains("API 密钥"));
    assert_eq!(app.pending_onboard_models_id, None);
    app.start_onboard_models_fetch("custom", "sk-1", " ");
    assert!(app.onboard_models.hint.contains("接口地址"));

    // 成功拉取：去重、去空、排序，且进行中重复点击会被忽略。
    let body = r#"{"data":[{"id":"m-b"},{"id":"m-a"},{"id":"m-a"},{"id":"  "}]}"#;
    let base_ok = spawn_mock_llm("200 OK", "application/json", body);
    app.start_onboard_models_fetch("custom", "sk-1", &base_ok);
    let first_id = app.pending_onboard_models_id.expect("应已入队");
    assert!(app.onboard_models.loading);
    app.start_onboard_models_fetch("custom", "sk-1", &base_ok);
    assert_eq!(app.pending_onboard_models_id, Some(first_id));

    // 过期请求序号回包被丢弃，不影响在途请求。
    app.finish_onboard_models(first_id.wrapping_add(99), Ok(vec!["stale".into()]));
    assert!(app.onboard_models.loading);
    assert!(app.onboard_models.models.is_empty());

    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while app.onboard_models.loading && std::time::Instant::now() < deadline {
        app.step(&rx, &mut last_tick).unwrap();
        thread::sleep(Duration::from_millis(10));
    }
    assert!(!app.onboard_models.loading);
    assert_eq!(app.onboard_models.models, vec!["m-a", "m-b"]);
    assert!(app.onboard_models.hint.contains('2'));

    // 切换供应商（reset_onboard_models）清空旧候选并作废在途序号。
    app.reset_onboard_models();
    assert!(app.onboard_models.models.is_empty());
    assert!(app.onboard_models.hint.is_empty());
    app.finish_onboard_models(first_id, Ok(vec!["late".into()]));
    assert!(app.onboard_models.models.is_empty());

    // 404 返回不支持获取模型列表提示。
    let base_404 = spawn_mock_llm("404 Not Found", "application/json", "{}");
    app.start_onboard_models_fetch("custom", "sk-1", &base_404);
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while app.onboard_models.loading && std::time::Instant::now() < deadline {
        app.step(&rx, &mut last_tick).unwrap();
        thread::sleep(Duration::from_millis(10));
    }
    assert!(app.onboard_models.hint.contains("不支持"));

    // sim-call 未指定 planet 时走 deepseek（无后台线程时不触发真实外网请求）。
    app.worker = None;
    let r = send_cmd(&mut app, r#"{"cmd":"sim-call","key":"sk-ds"}"#);
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(r["speech"], "后台线程不在，呼叫发不出去");

    let _ = std::fs::remove_dir_all(&dirs.home);
}

#[derive(Default)]
struct RecordingOnboardPlatform {
    synced: std::sync::Mutex<Vec<whisker_platform::onboard::OnboardUiMode>>,
    actions: std::sync::Mutex<Vec<whisker_platform::onboard::OnboardUiAction>>,
}

impl RecordingOnboardPlatform {
    fn last_mode(&self) -> Option<whisker_platform::onboard::OnboardUiMode> {
        self.synced.lock().unwrap().last().cloned()
    }
    fn push(&self, action: whisker_platform::onboard::OnboardUiAction) {
        self.actions.lock().unwrap().push(action);
    }
}

macro_rules! fwd_headless {
    ($(fn $name:ident(&self $(, $arg:ident : $ty:ty)*) -> $ret:ty;)*) => {
        $(fn $name(&self $(, $arg: $ty)*) -> $ret {
            whisker_platform::headless::HeadlessPlatform.$name($($arg),*)
        })*
    };
}

impl whisker_platform::platform::Platform for RecordingOnboardPlatform {
    fn name(&self) -> &'static str {
        "recording-onboard"
    }
    fwd_headless! {
        fn session(&self) -> std::io::Result<whisker_platform::info::SessionInfo>;
        fn memory(&self) -> std::io::Result<whisker_platform::info::MemoryInfo>;
        fn local_offset_secs(&self, unix: whisker_core::time::UnixMs) -> i32;
        fn monitors(&self) -> std::io::Result<Vec<whisker_platform::info::Monitor>>;
        fn cursor_pos(&self) -> std::io::Result<Point>;
        fn open_surface(&self, pos: Point, size: Point) -> std::io::Result<Box<dyn whisker_platform::surface::Surface>>;
        fn open_control(&self, id: &str) -> std::io::Result<Box<dyn whisker_platform::platform::ControlListener>>;
        fn control_request(&self, id: &str, line: &str) -> std::io::Result<String>;
        fn capture_region(&self, region: whisker_core::geom::Rect) -> std::io::Result<whisker_render::frame::Frame>;
        fn left_button_down(&self) -> std::io::Result<bool>;
        fn foreground(&self) -> std::io::Result<Option<whisker_platform::info::ForegroundInfo>>;
        fn focused_is_password(&self) -> std::io::Result<bool>;
        fn visible_windows(&self) -> std::io::Result<Vec<whisker_platform::info::RawWindow>>;
        fn last_input_ms(&self) -> std::io::Result<u64>;
        fn boot_time(&self) -> std::io::Result<whisker_core::time::UnixMs>;
        fn try_lock(&self, name: &str) -> std::io::Result<Option<Box<dyn whisker_platform::platform::NamedLock>>>;
    }
    fn sync_onboard_ui(&self, mode: &whisker_platform::onboard::OnboardUiMode) {
        self.synced.lock().unwrap().push(mode.clone());
    }
    fn drain_onboard_ui_actions(&self) -> Vec<whisker_platform::onboard::OnboardUiAction> {
        std::mem::take(&mut *self.actions.lock().unwrap())
    }
}

#[test]
fn act1_note_ui_syncs_mode_saves_profile_and_protects_replay() {
    use std::sync::Arc;
    use whisker_core::{event::Event, stats::Breed};
    use whisker_platform::onboard::{OnboardUiAction, OnboardUiMode, age_months_to_tenths};

    let dirs = scratch("note-ui");
    let (mut app, rx) = app(monitors(), Point::new(0, 0), None);
    let plat = Arc::new(RecordingOnboardPlatform::default());
    app.dirs = dirs.clone();
    app.profile_path = dirs.home.join("profile.json");
    app.worker = None;
    app.platform = Arc::clone(&plat) as Arc<dyn whisker_platform::platform::Platform>;
    let mut last_tick = None;

    // 1. 第一幕 Dropping / WaitingClick 阶段下发 OnboardUiMode::Package。
    send_cmd(&mut app, r#"{"cmd":"sim-onboard","act":"package"}"#);
    assert!(matches!(
        plat.last_mode(),
        Some(OnboardUiMode::Package { .. })
    ));
    advance(&mut app, &rx, &mut last_tick, 1200);
    assert!(matches!(
        plat.last_mode(),
        Some(OnboardUiMode::Package { .. })
    ));

    // 2. 非法品种被安全忽略，不改 World 也不落盘。
    let (init_breed, init_age) = (app.world.breed(), app.world.age_months());
    plat.push(OnboardUiAction::NoteSet {
        breed: "unknown_cat".into(),
        age_tenths: 100,
    });
    app.poll_onboard_ui().unwrap();
    app.sync_onboard_ui();
    assert_eq!(app.world.breed(), init_breed);
    assert_eq!(app.world.age_months().to_bits(), init_age.to_bits());
    assert!(!app.profile_path.exists());

    // 3. 合法 NoteSet 更新 World、同步平台模式并保存档案。
    plat.push(OnboardUiAction::NoteSet {
        breed: "ragdoll".into(),
        age_tenths: 185,
    });
    app.poll_onboard_ui().unwrap();
    app.sync_onboard_ui();
    assert_eq!(app.world.breed(), Breed::Ragdoll);
    assert_eq!(age_months_to_tenths(app.world.age_months()), 185);
    assert!(matches!(
        plat.last_mode(),
        Some(OnboardUiMode::Package { ref breed, ref breed_label, age_tenths: 185, .. })
            if breed == "ragdoll" && breed_label == "布偶猫"
    ));
    let saved = crate::profile::load(&app.profile_path).unwrap().unwrap();
    assert_eq!(saved.breed.as_deref(), Some("ragdoll"));
    assert_eq!(saved.age_months, Some(18.5));

    // 4. 同毫秒连点 NoteShuffle 产生不同结果并持续落盘。
    plat.push(OnboardUiAction::NoteShuffle);
    app.poll_onboard_ui().unwrap();
    let after1 = (
        app.world.breed(),
        age_months_to_tenths(app.world.age_months()),
    );
    plat.push(OnboardUiAction::NoteShuffle);
    app.poll_onboard_ui().unwrap();
    app.sync_onboard_ui();
    let after2 = (
        app.world.breed(),
        age_months_to_tenths(app.world.age_months()),
    );
    assert_ne!(after1, (Breed::Ragdoll, 185));
    assert_ne!(after2, after1);
    let saved2 = crate::profile::load(&app.profile_path).unwrap().unwrap();
    assert_eq!(saved2.breed.as_deref(), Some(after2.0.as_str()));
    assert_eq!(age_months_to_tenths(saved2.age_months.unwrap()), after2.1);

    // 5. 点击进入 Opening 或跳至 Settle 时悬浮条自动切回 Hidden。
    app.world.handle(Event::DragStart { pos: app.world.pos });
    app.sync_onboard_ui();
    assert_eq!(plat.last_mode(), Some(OnboardUiMode::Hidden));
    send_cmd(&mut app, r#"{"cmd":"sim-onboard","act":"settle"}"#);
    assert_eq!(plat.last_mode(), Some(OnboardUiMode::Hidden));

    // 6. 重播模式仍展示便签条，但修改与随机均不覆盖 World 或档案文件。
    let raw_before = std::fs::read(&app.profile_path).unwrap();
    let now = app.clock.mono();
    app.feed(vec![Event::OnboardStart {
        act: OnboardAct::Package,
        replay: true,
        name: String::new(),
        now,
    }])
    .unwrap();
    app.sync_onboard_ui();
    assert!(matches!(
        plat.last_mode(),
        Some(OnboardUiMode::Package { .. })
    ));
    plat.push(OnboardUiAction::NoteSet {
        breed: "siamese".into(),
        age_tenths: 60,
    });
    plat.push(OnboardUiAction::NoteShuffle);
    app.poll_onboard_ui().unwrap();
    app.sync_onboard_ui();
    assert_eq!(
        (
            app.world.breed(),
            age_months_to_tenths(app.world.age_months())
        ),
        after2
    );
    assert_eq!(std::fs::read(&app.profile_path).unwrap(), raw_before);

    let _ = std::fs::remove_dir_all(&dirs.home);
}
