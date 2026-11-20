//! 运行时主循环的测试：假窗口配 headless 平台，搭出不碰 OS 的实例。

use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    rc::Rc,
    sync::atomic::AtomicBool,
};

use whisker_platform::headless::HeadlessPlatform;
use whisker_platform::{info::SessionEvent, surface::UiEvent};

use super::*;

mod brain;
mod brain_rewrite;
mod builtin;
mod default_lines;
mod flavor;
mod llm_fail;
mod loop_and_display;
mod mod_tools;
mod mods;
mod onboard;
mod peers;
mod terrain;
mod terrain_control;
mod terrain_recheck;

/// 假窗口背后的脚本：测试往里塞事件，窗口倒出来；弹过几次菜单、被挪到过哪里也记在这里。
#[derive(Default)]
struct Script {
    inbox: RefCell<VecDeque<UiEvent>>,
    menus: Cell<usize>,
    /// 弹出菜单默认返回的选择下标，None 表示取消。
    menu_choice: Cell<Option<usize>>,
    moves: RefCell<Vec<Point>>,
    /// 钩子被重装了几次。
    rearms: Cell<usize>,
    /// 置位后上屏失败，用来造主循环中途出错。
    fail_present: Cell<bool>,
}

struct FakeSurface(Rc<Script>);

impl Surface for FakeSurface {
    fn pump(&mut self, _timeout_ms: u32) -> bool {
        true
    }

    fn start_sensors(&mut self) -> io::Result<SensorReport> {
        Ok(SensorReport {
            input: true,
            keyboard: true,
            foreground: true,
            session: true,
        })
    }

    fn drain(&mut self) -> Vec<UiEvent> {
        self.0.inbox.borrow_mut().drain(..).collect()
    }

    fn rect(&self) -> io::Result<Rect> {
        Ok(Rect::new(0, 0, 192, 288))
    }

    fn present(&mut self, _frame: &Frame) -> io::Result<()> {
        if self.0.fail_present.get() {
            return Err(io::Error::other("测试：上屏失败"));
        }
        Ok(())
    }

    fn move_to(&mut self, pos: Point) -> io::Result<()> {
        self.0.moves.borrow_mut().push(pos);
        Ok(())
    }

    fn set_click_through(&mut self, _on: bool) -> io::Result<()> {
        Ok(())
    }

    fn capture_mouse(&mut self, _on: bool) {}

    fn popup_menu(&mut self, _items: &[&str]) -> io::Result<Option<usize>> {
        self.0.menus.set(self.0.menus.get() + 1);
        Ok(self.0.menu_choice.get())
    }

    fn dpi_scale(&self) -> f32 {
        1.0
    }

    fn snapshot(&self) -> io::Result<Frame> {
        Err(io::Error::other("fake"))
    }

    fn rearm_sensors(&mut self) -> io::Result<()> {
        self.0.rearms.set(self.0.rearms.get() + 1);
        Ok(())
    }
}

pub(super) fn monitors() -> Vec<Monitor> {
    vec![Monitor {
        bounds: Rect::new(0, 0, 1920, 1080),
        work: Rect::new(0, 0, 1920, 1040),
        primary: true,
    }]
}

/// 把本地时刻钉到下午三点半，离早上好、午饭、晚饭三个时段都远，返回该用的时区偏移。
/// headless 平台的时区是 UTC，测试要是跟着真实钟点走，UTC 5 点到 11 点里每个新建的实例第一拍都说“早上好”，
/// 断言猫说了什么的测试在那六个小时里天天红。
fn neutral_offset(clock: &Clock) -> i32 {
    let (_, now) = local_parts(clock.unix(), 0);
    let want = 15 * 3600 + 1800;
    ((want as i64 - i64::from(now.0)).rem_euclid(86_400)) as i32
}

/// 一个不碰 OS 的实例：平台是 headless，真实光标停在原点，窗口开在 `pos`。
/// 本地时刻钉在下午三点半，不跟真实钟点走；要用别的时段的测试自己再设 `clock_override`。
pub(super) fn app(
    monitors: Vec<Monitor>,
    pos: Point,
    surface: Option<Box<dyn Surface>>,
) -> (App, Receiver<ControlRequest>) {
    let (control_tx, control_rx) = mpsc::channel();
    drop(control_tx);
    let clock = Clock::new();
    let clock_override = Some((neutral_offset(&clock), MonoMs(u64::MAX)));
    let look = Look::orange();
    // 与 run 一样：窗口按整窗开，上面 96 留给气泡。
    let frame = first_frame(&look, 1.0).unwrap();
    let size = Point::new(frame.width as i32, frame.height as i32);
    let work = Monitor::primary(&monitors)
        .map(|m| m.work)
        .unwrap_or_default();
    let app = App {
        id: "test".into(),
        platform: Arc::new(HeadlessPlatform),
        surface,
        world: World::new(pos, size, work, 7),
        look,
        font: None,
        scale: 1.0,
        scale_pinned: true,
        frame,
        bubble_actions: Vec::new(),
        logger: Logger::stderr(LogLevel::Error),
        clock,
        monitors,
        monitor: 0,
        drag_anchor: None,
        cursor_warned: false,
        idle_warned: false,
        snapshot_warned: false,
        tracked_warned: false,
        peer_warned: false,
        cursor_override: None,
        focus_dirty: false,
        last_snapshot: MonoMs(0),
        last_fast_poll: None,
        last_extra_fast_poll: Vec::new(),
        usage_log: None,
        usage_lock: None,
        last_hub_check: MonoMs(0),
        hub_retry_ms: HUB_ELECT_MS,
        last_peer_sync: None,
        peer_pings: Vec::new(),
        relayout_requested: false,
        idle_override: None,
        focus_override: None,
        clock_override,
        windows_override: None,
        pending_real_snapshot: false,
        password_override: None,
        last_password_check: MonoMs(0),
        last_password_focus: false,
        sensors: None,
        frames: 0,
        fps_window_start: MonoMs(0),
        fps_window_frames: 0,
        current_fps: 0.0,
        last_debug_push: MonoMs(0),
        debug_terrain_cache: None,
        debug_feedback: None,
        debug_feedback_seq: 0,
        debug_log: std::collections::VecDeque::new(),
        debug_log_seq: 0,
        debug_log_text: String::new(),
        pending_drag_release: None,
        started: MonoMs(0),
        exit_code: None,
        profile_path: std::path::PathBuf::from("/tmp/voocat-test/profile.json"),
        reminders_path: std::path::PathBuf::from("/tmp/voocat-test/reminders.json"),
        last_save: MonoMs(0),
        mods: super::mods::Mods::empty(),
        settings: crate::settings::AppSettings::default(),
        persona: context::Persona::default(),
        brain: None,
        llm_fail: crate::llm_fail::FailureReporter::default(),
        memory_without_brain: super::brain::Memory::default(),
        worker: Some(super::worker::Worker::spawn().unwrap()),
        modal_time: Duration::ZERO,
        suspended_since: None,
        last_speech: None,
        last_behavior: None,
        dirs: AppDirs {
            home: std::path::PathBuf::from("/tmp/voocat-test"),
        },
        log_path: String::new(),
        pipe_death: None,
        pending_onboard_call: None,
        next_onboard_ping_id: 1,
        last_onboard_ui: whisker_platform::onboard::OnboardUiMode::Hidden,
    };
    (app, control_rx)
}

/// 带 fake 窗口的实例，脚本一并交回给测试接着用。
fn app_with_window(inbox: Vec<UiEvent>) -> (App, Receiver<ControlRequest>, Rc<Script>) {
    let script = Rc::new(Script {
        inbox: RefCell::new(inbox.into()),
        menus: Cell::new(0),
        ..Script::default()
    });
    let (app, rx) = app(
        monitors(),
        Point::new(0, 0),
        Some(Box::new(FakeSurface(script.clone()))),
    );
    (app, rx, script)
}

struct MockSettingsPlatform {
    autostart: AtomicBool,
    focus_calls: std::sync::atomic::AtomicUsize,
    patch: std::sync::Mutex<Option<whisker_platform::settings::SettingsPatch>>,
}

impl Platform for MockSettingsPlatform {
    fn name(&self) -> &'static str {
        "mock-settings"
    }
    fn monitors(&self) -> io::Result<Vec<Monitor>> {
        HeadlessPlatform.monitors()
    }
    fn cursor_pos(&self) -> io::Result<Point> {
        HeadlessPlatform.cursor_pos()
    }
    fn session(&self) -> io::Result<whisker_platform::info::SessionInfo> {
        HeadlessPlatform.session()
    }
    fn memory(&self) -> io::Result<whisker_platform::info::MemoryInfo> {
        HeadlessPlatform.memory()
    }
    fn open_surface(&self, pos: Point, size: Point) -> io::Result<Box<dyn Surface>> {
        HeadlessPlatform.open_surface(pos, size)
    }
    fn open_control(
        &self,
        id: &str,
    ) -> io::Result<Box<dyn whisker_platform::platform::ControlListener>> {
        HeadlessPlatform.open_control(id)
    }
    fn control_request(&self, id: &str, line: &str) -> io::Result<String> {
        HeadlessPlatform.control_request(id, line)
    }
    fn local_offset_secs(&self, unix: whisker_core::time::UnixMs) -> i32 {
        HeadlessPlatform.local_offset_secs(unix)
    }
    fn capture_region(&self, region: Rect) -> io::Result<Frame> {
        HeadlessPlatform.capture_region(region)
    }
    fn left_button_down(&self) -> io::Result<bool> {
        HeadlessPlatform.left_button_down()
    }
    fn foreground(&self) -> io::Result<Option<whisker_platform::info::ForegroundInfo>> {
        HeadlessPlatform.foreground()
    }
    fn focused_is_password(&self) -> io::Result<bool> {
        HeadlessPlatform.focused_is_password()
    }
    fn visible_windows(&self) -> io::Result<Vec<whisker_platform::info::RawWindow>> {
        HeadlessPlatform.visible_windows()
    }
    fn last_input_ms(&self) -> io::Result<u64> {
        HeadlessPlatform.last_input_ms()
    }
    fn boot_time(&self) -> io::Result<whisker_core::time::UnixMs> {
        HeadlessPlatform.boot_time()
    }
    fn try_lock(&self, name: &str) -> io::Result<Option<Box<dyn NamedLock>>> {
        HeadlessPlatform.try_lock(name)
    }
    fn autostart_status(&self) -> io::Result<bool> {
        Ok(self.autostart.load(Ordering::Relaxed))
    }
    fn set_autostart(&self, enabled: bool) -> io::Result<()> {
        self.autostart.store(enabled, Ordering::Relaxed);
        Ok(())
    }
    fn open_settings_dialog(
        &self,
        _view: &whisker_platform::settings::SettingsView,
    ) -> io::Result<Option<whisker_platform::settings::SettingsPatch>> {
        Ok(self.patch.lock().unwrap().take())
    }
    fn focus_onboard_nameplate(&self) {
        self.focus_calls.fetch_add(1, Ordering::Relaxed);
    }
}

#[test]
fn tray_menu_quit_exits_and_settings_dialog_applies_patch() {
    let dir = std::env::temp_dir().join(format!("voocat-r8-runtime-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let dirs = AppDirs { home: dir.clone() };
    dirs.ensure().unwrap();

    // 1. 托盘菜单选“退出 VooCat”（下标 3）：首次进入退出演出，再次选择立即跳过并干净退出。
    let (mut app_quit, rx_quit, script_quit) = app_with_window(vec![UiEvent::TrayMenu]);
    script_quit.menu_choice.set(Some(3));
    let mut tick = None;
    app_quit.step(&rx_quit, &mut tick).unwrap();
    assert_eq!(app_quit.exit_code, None);
    assert!(app_quit.world.is_departing());
    assert_eq!(script_quit.menus.get(), 1);
    script_quit.menu_choice.set(Some(3));
    script_quit.inbox.borrow_mut().push_back(UiEvent::TrayMenu);
    app_quit.step(&rx_quit, &mut tick).unwrap();
    assert_eq!(app_quit.exit_code, Some(0));
    assert_eq!(script_quit.menus.get(), 2);

    // 2. 设置面板保存后应更新音量、静音、开机自启、提醒表与大模型配置。
    let patch = whisker_platform::settings::SettingsPatch {
        llm_enabled: false,
        llm_provider: "glm".into(),
        llm_model: String::new(),
        llm_base_url: String::new(),
        llm_api_key: None,
        volume: 42,
        muted: true,
        autostart: true,
        wander: whisker_core::behavior::WanderFrequency::Off,
        do_not_disturb: false,
        gaze_mode: whisker_core::gaze::GazeMode::Action,
        shadow_style: whisker_platform::settings::ShadowStyleSetting::Dark,
        data_dir: None,
        add_reminders: vec![whisker_platform::settings::NewReminder {
            text: "站起来走走".into(),
            every_minutes: 30,
            from: None,
            to: None,
        }],
        remove_reminder_ids: vec![],
        start_new_instance: false,
        stop_instance_ids: vec![],
    };
    let platform = Arc::new(MockSettingsPlatform {
        autostart: AtomicBool::new(false),
        focus_calls: std::sync::atomic::AtomicUsize::new(0),
        patch: std::sync::Mutex::new(Some(patch)),
    });
    let (mut app_cfg, rx_cfg, _script_cfg) = app_with_window(vec![UiEvent::OpenSettings]);
    app_cfg.dirs = dirs.clone();
    app_cfg.reminders_path = dirs.config_dir().join("reminders.json");
    app_cfg.platform = platform.clone();
    let mut tick2 = None;
    app_cfg.step(&rx_cfg, &mut tick2).unwrap();

    assert_eq!(app_cfg.settings.volume, 42);
    assert!(app_cfg.settings.muted);
    assert_eq!(
        app_cfg.world.wander(),
        whisker_core::behavior::WanderFrequency::Off
    );
    assert_eq!(status::status(&app_cfg)["settings"]["volume"], 42);
    assert_eq!(status::status(&app_cfg)["settings"]["effective_volume"], 0);
    assert_eq!(status::status(&app_cfg)["settings"]["wander"], "off");
    assert!(platform.autostart_status().unwrap());
    assert_eq!(
        crate::reminders::load(&app_cfg.reminders_path)
            .unwrap()
            .len(),
        1
    );

    // 3. 控制管道 reload-settings 能重读磁盘上的最新音量。
    crate::settings::save(
        &dirs,
        &crate::settings::AppSettings {
            volume: 65,
            muted: false,
            wander: whisker_core::behavior::WanderFrequency::Normal,
            window_terrain: false,
            do_not_disturb: false,
            gaze_mode: whisker_core::gaze::GazeMode::Action,
            shadow_style: whisker_platform::settings::ShadowStyleSetting::Dark,
        },
    )
    .unwrap();
    let parsed = control::parse(r#"{"cmd":"reload-settings"}"#).unwrap();
    let reply = control::handle(&mut app_cfg, parsed);
    assert_eq!(reply["ok"], true, "{reply}");
    assert_eq!(reply["volume"], 65);
    assert_eq!(reply["wander"], "normal");
    assert_eq!(reply["window_terrain"], false);
    assert_eq!(app_cfg.settings.effective_volume(), 65);
    assert_eq!(
        app_cfg.world.wander(),
        whisker_core::behavior::WanderFrequency::Normal
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn settings_dialog_renames_cat_and_deletes_instances_safely() {
    let dir = std::env::temp_dir().join(format!("voocat-r10-settings-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let dirs = AppDirs { home: dir.clone() };
    dirs.ensure().unwrap();
    std::fs::create_dir_all(dirs.instance_dir("test")).unwrap();
    std::fs::create_dir_all(dirs.instance_dir("cat-2")).unwrap();
    std::fs::write(
        dirs.config_dir().join("persona.toml"),
        "name = \"旧名\"\ntraits = \"爱打盹\"\n",
    )
    .unwrap();
    std::fs::write(dirs.config_dir().join("onboard.json"), "{\"done\":true}").unwrap();

    // 1. 改猫名保留原有 traits 并热更新 persona.name。
    struct RenamePlatform {
        new_name: Option<String>,
        delete_ids: Vec<String>,
        return_patch: bool,
    }
    impl Platform for RenamePlatform {
        fn name(&self) -> &'static str {
            "mock-r10"
        }
        fn monitors(&self) -> io::Result<Vec<Monitor>> {
            HeadlessPlatform.monitors()
        }
        fn cursor_pos(&self) -> io::Result<Point> {
            HeadlessPlatform.cursor_pos()
        }
        fn session(&self) -> io::Result<whisker_platform::info::SessionInfo> {
            HeadlessPlatform.session()
        }
        fn memory(&self) -> io::Result<whisker_platform::info::MemoryInfo> {
            HeadlessPlatform.memory()
        }
        fn open_surface(&self, pos: Point, size: Point) -> io::Result<Box<dyn Surface>> {
            HeadlessPlatform.open_surface(pos, size)
        }
        fn open_control(
            &self,
            id: &str,
        ) -> io::Result<Box<dyn whisker_platform::platform::ControlListener>> {
            HeadlessPlatform.open_control(id)
        }
        fn control_request(&self, id: &str, line: &str) -> io::Result<String> {
            HeadlessPlatform.control_request(id, line)
        }
        fn local_offset_secs(&self, unix: whisker_core::time::UnixMs) -> i32 {
            HeadlessPlatform.local_offset_secs(unix)
        }
        fn capture_region(&self, region: Rect) -> io::Result<Frame> {
            HeadlessPlatform.capture_region(region)
        }
        fn left_button_down(&self) -> io::Result<bool> {
            HeadlessPlatform.left_button_down()
        }
        fn foreground(&self) -> io::Result<Option<whisker_platform::info::ForegroundInfo>> {
            HeadlessPlatform.foreground()
        }
        fn focused_is_password(&self) -> io::Result<bool> {
            HeadlessPlatform.focused_is_password()
        }
        fn visible_windows(&self) -> io::Result<Vec<whisker_platform::info::RawWindow>> {
            HeadlessPlatform.visible_windows()
        }
        fn last_input_ms(&self) -> io::Result<u64> {
            HeadlessPlatform.last_input_ms()
        }
        fn boot_time(&self) -> io::Result<whisker_core::time::UnixMs> {
            HeadlessPlatform.boot_time()
        }
        fn try_lock(&self, name: &str) -> io::Result<Option<Box<dyn NamedLock>>> {
            HeadlessPlatform.try_lock(name)
        }
        fn open_settings_dialog(
            &self,
            _view: &whisker_platform::settings::SettingsView,
        ) -> io::Result<Option<whisker_platform::settings::SettingsPatch>> {
            assert_eq!(whisker_platform::settings::current_cat_name(), "旧名");
            whisker_platform::settings::set_new_cat_name(self.new_name.clone());
            for id in &self.delete_ids {
                whisker_platform::settings::push_delete_instance(id.clone());
            }
            Ok(self
                .return_patch
                .then(|| whisker_platform::settings::SettingsPatch {
                    llm_enabled: false,
                    llm_provider: "glm".into(),
                    llm_model: String::new(),
                    llm_base_url: String::new(),
                    llm_api_key: None,
                    volume: 50,
                    muted: false,
                    autostart: false,
                    wander: whisker_core::behavior::WanderFrequency::Normal,
                    do_not_disturb: false,
                    gaze_mode: whisker_core::gaze::GazeMode::Action,
                    shadow_style: whisker_platform::settings::ShadowStyleSetting::Dark,
                    data_dir: None,
                    add_reminders: vec![],
                    remove_reminder_ids: vec![],
                    start_new_instance: false,
                    stop_instance_ids: vec![],
                }))
        }
    }

    let (mut app_r10, rx_r10, script_r10) = app_with_window(vec![UiEvent::OpenSettings]);
    app_r10.dirs = dirs.clone();
    app_r10.persona.name = "旧名".into();
    app_r10.platform = Arc::new(RenamePlatform {
        new_name: Some("团子".into()),
        delete_ids: vec!["../escape".into()],
        return_patch: true,
    });
    let mut tick = None;
    app_r10.step(&rx_r10, &mut tick).unwrap();
    assert_eq!(app_r10.persona.name, "团子");
    let persona_toml = std::fs::read_to_string(dirs.config_dir().join("persona.toml")).unwrap();
    assert!(persona_toml.contains("团子") && persona_toml.contains("爱打盹"));

    // 2. 删除非当前实例后，再删当前最后一只实例：应清掉目录、移除 onboard.json 并进入礼貌退出。
    std::fs::remove_dir_all(dirs.instance_dir("cat-2")).unwrap();
    app_r10.persona.name = "旧名".into();
    app_r10.platform = Arc::new(RenamePlatform {
        new_name: None,
        delete_ids: vec!["test".into()],
        return_patch: false,
    });
    script_r10
        .inbox
        .borrow_mut()
        .push_back(UiEvent::OpenSettings);
    app_r10.step(&rx_r10, &mut tick).unwrap();
    assert!(!dirs.instance_dir("test").exists());
    assert!(!dirs.config_dir().join("onboard.json").exists());
    assert!(app_r10.world.is_departing());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn nameplate_click_refocuses_and_accepts_punctuation() {
    let platform = Arc::new(MockSettingsPlatform {
        autostart: AtomicBool::new(false),
        focus_calls: std::sync::atomic::AtomicUsize::new(0),
        patch: std::sync::Mutex::new(None),
    });
    let (mut app, rx, script) = app_with_window(vec![]);
    app.platform = platform.clone();
    let now = app.clock.mono();
    app.feed(vec![Event::OnboardStart {
        act: whisker_core::onboard::OnboardAct::Nameplate,
        replay: false,
        name: String::new(),
        now,
    }])
    .unwrap();
    script
        .inbox
        .borrow_mut()
        .push_back(UiEvent::LeftDown { x: 96, y: 60 });
    let mut tick = None;
    app.step(&rx, &mut tick).unwrap();
    assert_eq!(platform.focus_calls.load(Ordering::Relaxed), 1);

    // 标点符号与中英文混排均能通过铭牌校验并同步给内核状态机。
    app.submit_onboard_name("小·猫-1!", false).unwrap();
    assert_eq!(app.world.onboard_ui().unwrap().name_text, "小·猫-1!");
}
