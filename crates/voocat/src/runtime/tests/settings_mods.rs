//! 运行时打开设置面板时 Mod 回调、Token 用量加载器注入与取消关闭后的 Mod 重载测试。

use std::{
    fs,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
};

use whisker_llm::TokenUsage;
use whisker_platform::{
    headless::HeadlessPlatform,
    settings::{ModAction, ModHandler, TokenUsageView},
    surface::UiEvent,
};

use super::*;

fn scratch(tag: &str) -> std::path::PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!(
        "voocat-rt-settings-mods-{tag}-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

enum DialogAction {
    DisableHelloMod,
    CaptureHandlerOnly,
    InvokeStaleDisable(String),
}

struct ModSessionPlatform {
    action: Mutex<DialogAction>,
    seen_token: Mutex<Option<TokenUsageView>>,
    seen_disabled: Mutex<Option<bool>>,
    captured_handler: Mutex<Option<ModHandler>>,
    seen_session_tokens: Mutex<Vec<u64>>,
}

impl Platform for ModSessionPlatform {
    fn name(&self) -> &'static str {
        "mock-settings-mods"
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
        self.seen_session_tokens
            .lock()
            .unwrap()
            .push(whisker_platform::settings::current_session_token());
        let action = match &*self.action.lock().unwrap() {
            DialogAction::DisableHelloMod => DialogAction::DisableHelloMod,
            DialogAction::CaptureHandlerOnly => DialogAction::CaptureHandlerOnly,
            DialogAction::InvokeStaleDisable(id) => DialogAction::InvokeStaleDisable(id.clone()),
        };
        match action {
            DialogAction::DisableHelloMod => {
                let initial = whisker_platform::settings::initial_mods();
                assert!(initial.iter().any(|m| m.bundled), "应包含内置 Mod");
                let ext = initial
                    .iter()
                    .find(|m| m.id == "hello-mod")
                    .expect("应包含外部 Mod");
                assert!(!ext.bundled && ext.enabled);

                let loader = whisker_platform::settings::token_usage_loader()
                    .expect("应已注入 Token 加载器");
                *self.seen_token.lock().unwrap() = Some(loader());

                let handler = whisker_platform::settings::mod_handler().expect("应已注入 Mod 回调");
                let outcome = handler(ModAction::SetDisabled {
                    id: "hello-mod".into(),
                    disabled: true,
                })
                .unwrap();
                let after = outcome
                    .mods
                    .iter()
                    .find(|m| m.id == "hello-mod")
                    .expect("禁用后仍应保留在列表中");
                *self.seen_disabled.lock().unwrap() = Some(!after.enabled && after.error.is_none());
            }
            DialogAction::CaptureHandlerOnly => {
                let handler = whisker_platform::settings::mod_handler().expect("应已注入 Mod 回调");
                *self.captured_handler.lock().unwrap() = Some(handler);
            }
            DialogAction::InvokeStaleDisable(id) => {
                let stale = self
                    .captured_handler
                    .lock()
                    .unwrap()
                    .clone()
                    .expect("应已保存旧会话回调");
                stale(ModAction::SetDisabled { id, disabled: true }).unwrap();
            }
        }
        Ok(None)
    }
}

#[test]
fn open_settings_injects_clears_callbacks_and_reloads_mods_on_cancel() {
    let _guard = super::settings_dialog::SETTINGS_SESSION_TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let home = scratch("session");
    let dirs = AppDirs { home: home.clone() };
    dirs.ensure().unwrap();

    let ext_dir = dirs.mods_dir().join("hello-mod");
    fs::create_dir_all(&ext_dir).unwrap();
    fs::write(
        ext_dir.join("mod.toml"),
        "id = \"hello-mod\"\nname = \"问候\"\nversion = \"1.0.0\"\n",
    )
    .unwrap();
    fs::write(ext_dir.join("init.lua"), "-- ok\n").unwrap();

    let platform = Arc::new(ModSessionPlatform {
        action: Mutex::new(DialogAction::DisableHelloMod),
        seen_token: Mutex::new(None),
        seen_disabled: Mutex::new(None),
        captured_handler: Mutex::new(None),
        seen_session_tokens: Mutex::new(Vec::new()),
    });
    let (mut app_cfg, rx_cfg, _script) = app_with_window(vec![UiEvent::OpenSettings]);
    app_cfg.dirs = dirs.clone();
    app_cfg.platform = platform.clone();
    let (loaded_mods, reports) = crate::runtime::mods::Mods::load(dirs.mods_dir(), &app_cfg.clock);
    assert!(reports.iter().all(|r| r.ok), "{reports:?}");
    let before_active = loaded_mods.active_count();
    app_cfg.mods = loaded_mods;

    let unix = app_cfg.clock.unix();
    let (today, _) = local_parts(unix, app_cfg.platform.local_offset_secs(unix));
    crate::runtime::token_usage::record(
        &dirs,
        today,
        "deepseek",
        "deepseek-chat",
        TokenUsage {
            input_tokens: 120,
            output_tokens: 30,
            cache_read_tokens: 45,
            cache_write_tokens: 12,
        },
    )
    .unwrap();

    let mut tick = None;
    app_cfg.step(&rx_cfg, &mut tick).unwrap();

    assert_eq!(*platform.seen_disabled.lock().unwrap(), Some(true));
    let token = platform.seen_token.lock().unwrap().clone().unwrap();
    assert_eq!(token.today.requests, 1);
    assert_eq!(token.today.input_tokens, 120);
    assert_eq!(token.today.output_tokens, 30);
    assert_eq!(token.today.cache_read_tokens, 45);
    assert_eq!(token.today.cache_write_tokens, 12);
    assert_eq!(token.today.io_total(), 150);

    // 关闭面板后所有会话回调与快照必须清空。
    assert!(whisker_platform::settings::initial_mods().is_empty());
    assert!(whisker_platform::settings::mod_handler().is_none());
    assert!(whisker_platform::settings::token_usage_loader().is_none());

    // 即使点取消，运行时 Mod 也应已重载，活跃数减 1。
    assert_eq!(app_cfg.mods.active_count(), before_active - 1);

    let _ = fs::remove_dir_all(&home);
}

#[test]
fn stale_mod_handler_after_close_does_not_pollute_next_session() {
    let _guard = super::settings_dialog::SETTINGS_SESSION_TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let home = scratch("stale-token");
    let dirs = AppDirs { home: home.clone() };
    dirs.ensure().unwrap();
    for id in ["mod-a", "mod-b"] {
        let ext_dir = dirs.mods_dir().join(id);
        fs::create_dir_all(&ext_dir).unwrap();
        fs::write(
            ext_dir.join("mod.toml"),
            format!("id = \"{id}\"\nname = \"{id}\"\nversion = \"1.0.0\"\n"),
        )
        .unwrap();
        fs::write(ext_dir.join("init.lua"), "-- ok\n").unwrap();
    }

    let platform = Arc::new(ModSessionPlatform {
        action: Mutex::new(DialogAction::CaptureHandlerOnly),
        seen_token: Mutex::new(None),
        seen_disabled: Mutex::new(None),
        captured_handler: Mutex::new(None),
        seen_session_tokens: Mutex::new(Vec::new()),
    });
    let (mut app_cfg, rx_cfg, _script) = app_with_window(vec![UiEvent::OpenSettings]);
    app_cfg.dirs = dirs.clone();
    app_cfg.platform = platform.clone();
    let (loaded_mods, reports) = crate::runtime::mods::Mods::load(dirs.mods_dir(), &app_cfg.clock);
    assert!(reports.iter().all(|r| r.ok), "{reports:?}");
    let before_active = loaded_mods.active_count();
    app_cfg.mods = loaded_mods;

    // 会话 1：仅保存旧回调并关闭，不触发重载。
    let mut tick = None;
    app_cfg.step(&rx_cfg, &mut tick).unwrap();
    assert_eq!(whisker_platform::settings::current_session_token(), 0);
    assert_eq!(app_cfg.mods.active_count(), before_active);

    // 关闭后调用会话 1 旧回调，不得置位 mods_reload_requested。
    let stale = platform.captured_handler.lock().unwrap().clone().unwrap();
    stale(ModAction::SetDisabled {
        id: "mod-a".into(),
        disabled: true,
    })
    .unwrap();
    assert!(!whisker_platform::settings::take_session().mods_reload_requested);

    // 会话 2：打开期间调用会话 1 旧回调，关闭后不得污染会话 2 也不得触发重载。
    *platform.action.lock().unwrap() = DialogAction::InvokeStaleDisable("mod-b".into());
    let (mut app2, rx2, _script2) = app_with_window(vec![UiEvent::OpenSettings]);
    app2.dirs = dirs;
    app2.platform = platform.clone();
    app2.mods = app_cfg.mods;
    app2.step(&rx2, &mut tick).unwrap();

    let tokens = platform.seen_session_tokens.lock().unwrap().clone();
    assert_eq!(tokens.len(), 2);
    assert!(tokens[0] != 0 && tokens[1] != 0 && tokens[0] != tokens[1]);
    assert_eq!(whisker_platform::settings::current_session_token(), 0);
    assert_eq!(app2.mods.active_count(), before_active);

    let _ = fs::remove_dir_all(&home);
}
