//! 设置弹窗改猫名与安全删除实例集成测试；模型列表回调测试见 `model_fetcher`。

use whisker_platform::{headless::HeadlessPlatform, surface::UiEvent};

use super::super::*;
use super::SETTINGS_SESSION_TEST_LOCK;

mod model_fetcher;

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
                    pet_scale_pct: 100,
                    pomodoro_focus_mins: 25,
                    pomodoro_break_mins: 5,
                    accessory: "none".into(),
                    bubble_skin: "default".into(),
                    moonlight_tint: false,
                    ui_theme: "system".into(),
                    weather_mode: whisker_platform::settings::WeatherModeSetting::Off,
                    weather_manual: whisker_core::event::WeatherKind::Clear,
                    weather_city: String::new(),
                    ambient_sound: "off".into(),
                    ambient_volume: 60,
                    ambient_follow_pomodoro: false,
                    show_debug_menu: false,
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
