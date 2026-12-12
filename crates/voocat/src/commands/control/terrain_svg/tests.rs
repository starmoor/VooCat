//! 静态 SVG 地形诊断图渲染、隐私脱敏与参数校验单元测试。

use serde_json::json;

use super::*;

#[test]
fn empty_desktop_renders_valid_svg_with_required_layers() {
    let fixture = json!({
        "schema_version": 1,
        "source": "live",
        "scale": 1.0,
        "work": {"x": 0, "y": 0, "w": 1920, "h": 1040},
        "windows": []
    });
    let res = render_fixture_svg(&fixture).unwrap();
    assert_eq!(res.windows, 0);
    assert_eq!(res.occluders, 0);
    assert_eq!(res.platforms, 1);
    assert!(res.svg.starts_with("<svg "), "{}", res.svg);
    assert!(res.svg.trim_end().ends_with("</svg>"));
    for marker in [
        r#"id="area""#,
        r#"id="bottom-limit""#,
        r#"id="occluders""#,
        r#"id="raw""#,
        r#"id="safe""#,
        "work_floor:0",
        "min_jump_y=",
    ] {
        assert!(res.svg.contains(marker), "缺少 {marker}：{}", res.svg);
    }
    assert!(!res.svg.contains("NaN") && !res.svg.contains("inf"));
}

#[test]
fn multi_window_occlusion_and_bottom_limit_render_cleanly() {
    let fixture = json!({
        "scale": 1.0,
        "work": {"x": 0, "y": 0, "w": 1920, "h": 1040},
        "windows": [
            {"id": 10, "pid": 1, "rect": {"x": 600, "y": 500, "w": 220, "h": 400}, "title": "SECRET_TITLE", "app": "secret.exe"},
            {"id": 11, "pid": 2, "rect": {"x": 300, "y": 560, "w": 900, "h": 400}},
            {"id": 12, "pid": 3, "rect": {"x": 100, "y": 1030, "w": 400, "h": 200}}
        ]
    });
    let res = render_fixture_svg(&fixture).unwrap();
    assert_eq!(res.windows, 3);
    assert_eq!(res.occluders, 3);
    assert!(res.platforms >= 3, "{}", res.svg);
    assert!(res.svg.contains("win:10#0"));
    assert!(res.svg.contains("win:11#0"));
    assert!(res.svg.contains("bottom-limit"));
    assert!(!res.svg.contains("SECRET_TITLE"));
    assert!(!res.svg.contains("secret.exe"));
}

#[test]
fn xml_escaping_and_invalid_inputs_are_handled() {
    let fixture = json!({
        "source": r#"<bad & "quoted" 'src'>"#,
        "windows": []
    });
    let res = render_fixture_svg(&fixture).unwrap();
    assert!(
        res.svg
            .contains("&lt;bad &amp; &quot;quoted&quot; &apos;src&apos;&gt;")
    );
    assert!(!res.svg.contains(r#"<bad & "quoted""#));
    assert!(render_fixture_svg(&json!({"scale": 0, "windows": []})).is_err());
    assert!(render_fixture_svg(&json!({"scale": -1.0, "windows": []})).is_err());
    assert!(render_fixture_svg(&json!({})).is_err());
    assert!(parse_svg_path(Some("   "), "--svg").is_err());
    assert_eq!(parse_svg_path(Some("-"), "--svg").unwrap(), Some("-"));
}
