//! 设置面板关闭后旧 Mod 会话回调不得污染新会话的令牌隔离测试。

use std::{
    fs,
    sync::{Arc, Mutex},
};

use whisker_platform::{settings::ModAction, surface::UiEvent};

use super::super::*;
use super::{DialogAction, ModSessionPlatform, scratch};

#[test]
fn stale_mod_handler_after_close_does_not_pollute_next_session() {
    let _guard = super::super::settings_dialog::SETTINGS_SESSION_TEST_LOCK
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
