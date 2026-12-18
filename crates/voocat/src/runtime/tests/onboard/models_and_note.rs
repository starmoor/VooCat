//! 开箱第四幕异步拉取模型列表与第一幕便签条同步/落盘集成测试。

use std::{thread, time::Duration};

use whisker_core::{geom::Point, onboard::OnboardAct};

use super::super::{app, monitors};
use super::{advance, scratch, send_cmd, spawn_mock_llm};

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
