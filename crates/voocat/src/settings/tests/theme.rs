//! 全局 UI 主题预设持久化与补丁校验单元测试。

use super::*;

#[test]
fn ui_theme_defaults_round_trip_and_rejects_invalid_values() {
    let dirs = temp_dirs("ui-theme");

    // 1. 旧配置缺省 ui_theme 时无缝回退至 "system"。
    std::fs::write(path(&dirs), "volume = 60\nmuted = false\n").unwrap();
    let legacy = load(&dirs).unwrap();
    assert_eq!(legacy.ui_theme, DEFAULT_UI_THEME);
    assert_eq!(legacy.ui_theme, "system");

    // 2. 五种合法预设往返读写均保留规范化键名。
    for preset in ["system", "light", "dark", "warm-paper", "midnight"] {
        assert_eq!(parse_ui_theme_setting(preset), Some(preset));
        let settings = AppSettings {
            ui_theme: format!("  {preset}  "),
            ..AppSettings::default()
        };
        save(&dirs, &settings).unwrap();
        assert_eq!(load(&dirs).unwrap().ui_theme, preset);
    }

    // 3. 非法值在读盘、落盘与补丁应用中均被严格拒绝。
    std::fs::write(path(&dirs), "ui_theme = \"neon\"\n").unwrap();
    assert_eq!(load(&dirs).unwrap_err().kind(), io::ErrorKind::InvalidData);
    assert_eq!(parse_ui_theme_setting("neon"), None);
    assert_eq!(parse_ui_theme_setting("SYSTEM"), None);

    let bad = AppSettings {
        ui_theme: "neon".into(),
        ..AppSettings::default()
    };
    assert_eq!(
        save(&dirs, &bad).unwrap_err().kind(),
        io::ErrorKind::InvalidInput
    );

    let mut cur = AppSettings::default();
    assert_eq!(
        crate::settings::patch::apply_ui_theme_patch(&mut cur, "midnight").unwrap(),
        "midnight"
    );
    assert_eq!(cur.ui_theme, "midnight");
    assert_eq!(
        crate::settings::patch::apply_ui_theme_patch(&mut cur, "invalid")
            .unwrap_err()
            .kind(),
        io::ErrorKind::InvalidInput
    );
    assert_eq!(cur.ui_theme, "midnight");

    let _ = std::fs::remove_dir_all(&dirs.home);
}
