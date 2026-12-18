//! 运行时托盘退出、设置弹窗应用补丁、改猫名删实例与开箱铭牌聚焦测试。

use whisker_platform::{headless::HeadlessPlatform, surface::UiEvent};

use super::*;

/// 串行化访问全局设置面板会话状态（`SESSION_EXTRAS` / `MODEL_FETCHER`）的测试。
pub(super) static SETTINGS_SESSION_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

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
    let _guard = SETTINGS_SESSION_TEST_LOCK.lock().unwrap();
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
            weekdays: None,
        }],
        remove_reminder_ids: vec![],
        set_reminder_enabled: vec![],
        prune_done_reminders: false,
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
    let _guard = SETTINGS_SESSION_TEST_LOCK.lock().unwrap();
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
                    set_reminder_enabled: vec![],
                    prune_done_reminders: false,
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

#[test]
fn settings_dialog_injects_and_clears_model_fetcher_with_saved_key() {
    use std::io::{Read, Write};
    use std::net::TcpListener;

    let _guard = SETTINGS_SESSION_TEST_LOCK.lock().unwrap();
    let dir = std::env::temp_dir().join(format!("voocat-r45-fetcher-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let dirs = AppDirs { home: dir.clone() };
    dirs.ensure().unwrap();

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let scheme = "http";
    let base_url = format!("{scheme}://{addr}/v1");
    let other_url = format!("{scheme}://127.0.0.1:1/v1");
    std::thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
            let mut buf = [0u8; 4096];
            let n = stream.read(&mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]);
            let (status, body) = if req.contains("Bearer sk-saved-45") {
                ("200 OK", r#"{"data":[{"id":"m2"},{"id":"m1"}]}"#)
            } else {
                ("401 Unauthorized", "{}")
            };
            let resp = format!(
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(resp.as_bytes());
        }
    });

    crate::llm_config::save(
        &dirs,
        &crate::llm_config::LlmConfig {
            enabled: Some(true),
            provider: "custom".into(),
            base_url: Some(base_url.clone()),
            api_key: Some("sk-saved-45".into()),
            model: Some("m1".into()),
        },
        false,
    )
    .unwrap();

    struct FetcherPlatform {
        base_url: String,
        other_url: String,
        seen: std::sync::Mutex<Option<Vec<String>>>,
    }
    impl Platform for FetcherPlatform {
        fn name(&self) -> &'static str {
            "mock-fetcher"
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
            let fetcher = whisker_platform::settings::model_fetcher().expect("应已注入回调");
            let list = fetcher(whisker_platform::settings::ModelListRequest {
                provider: "custom".into(),
                base_url: self.base_url.clone(),
                api_key: String::new(),
            })
            .expect("同地址应复用已保存密钥");
            *self.seen.lock().unwrap() = Some(list);
            let err = fetcher(whisker_platform::settings::ModelListRequest {
                provider: "custom".into(),
                base_url: self.other_url.clone(),
                api_key: String::new(),
            })
            .unwrap_err();
            assert!(err.contains("API 密钥"), "{err}");
            Ok(None)
        }
    }

    let platform = Arc::new(FetcherPlatform {
        base_url,
        other_url,
        seen: std::sync::Mutex::new(None),
    });
    let (mut app_cfg, rx_cfg, _script) = app_with_window(vec![UiEvent::OpenSettings]);
    app_cfg.dirs = dirs.clone();
    app_cfg.platform = platform.clone();
    let mut tick = None;
    app_cfg.step(&rx_cfg, &mut tick).unwrap();
    assert_eq!(
        platform.seen.lock().unwrap().as_deref(),
        Some(["m1".to_string(), "m2".to_string()].as_slice())
    );
    assert!(
        whisker_platform::settings::model_fetcher().is_none(),
        "关闭后应清除回调"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
