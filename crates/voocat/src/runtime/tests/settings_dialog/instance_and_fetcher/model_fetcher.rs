//! 设置弹窗模型列表拉取回调注入与已保存密钥复用集成测试。

use whisker_platform::{headless::HeadlessPlatform, surface::UiEvent};

use super::super::super::*;
use super::SETTINGS_SESSION_TEST_LOCK;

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
