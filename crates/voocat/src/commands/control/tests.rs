//! `commands::control` 的离线解析与文本格式化单元测试。

use super::*;

#[test]
fn status_text_reads_the_rect_the_instance_reports() {
    let v = json!({
        "ok": true, "id": "cat-1", "pid": 7, "uptime_ms": 4000, "frames": 50,
        "scale": 1.5, "click_through": true,
        "rect": {"x": 100, "y": 200, "w": 288, "h": 288},
        "memory": {"working_set_bytes": 4096, "private_bytes": 2048},
        "session": {"id": 1, "interactive": true},
        "log": "C:/x.log"
    });
    let text = status_text(&v);
    assert!(text.contains("位置 100 200 尺寸 288 288"), "{text}");
    assert!(text.contains("运行 4 秒 50 帧"), "{text}");
    assert!(text.contains("工作集 4 KB 私有 2 KB"), "{text}");
    let mut broken = v.clone();
    broken["memory"] = json!({ "error": "nope" });
    assert!(status_text(&broken).contains("工作集 0 KB"));
    assert!(!status_text(&broken).contains("null"));
}

#[test]
fn read_bounded_enforces_limit_and_utf8() {
    let ok = read_bounded(&b"[1,2]"[..], 5, "--file").unwrap();
    assert_eq!(ok, "[1,2]");
    let over = read_bounded(&b"[1,23]"[..], 5, "--file").unwrap_err();
    assert_eq!(over.kind(), io::ErrorKind::InvalidInput);
    assert!(over.to_string().contains("上限"), "{over}");
    let bad_utf8 = read_bounded(&[0xffu8, 0xfe][..], 8, "--file").unwrap_err();
    assert_eq!(bad_utf8.kind(), io::ErrorKind::InvalidInput);
    assert!(bad_utf8.to_string().contains("UTF-8"), "{bad_utf8}");
    let missing =
        load_sim_windows_json(Some("/nonexistent/voocat-sim-win.json"), None).unwrap_err();
    assert_eq!(missing.kind(), io::ErrorKind::NotFound);
}

#[test]
fn sim_windows_file_reads_fixture_and_rejects_oversized() {
    let dir = std::env::temp_dir().join(format!("voocat-sim-win-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let good = dir.join("ok.json");
    std::fs::write(&good, r#"[{"id":1,"x":0,"y":0,"w":100,"h":100}]"#).unwrap();
    let (label, text) = load_sim_windows_json(good.to_str(), None).unwrap();
    assert_eq!(label, "--file");
    assert!(serde_json::from_str::<Value>(&text).unwrap().is_array());
    let big = dir.join("big.json");
    std::fs::write(&big, vec![b' '; whisker_platform::framing::MAX_LINE + 1]).unwrap();
    let err = load_sim_windows_json(big.to_str(), None).unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
    let _ = std::fs::remove_dir_all(&dir);
}
