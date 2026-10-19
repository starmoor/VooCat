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

#[test]
fn extract_sim_windows_accepts_array_and_fixture_only_when_allowed() {
    let bare = json!([{"id": 1, "x": 0, "y": 0, "w": 100, "h": 100}]);
    assert_eq!(
        terrain::extract_sim_windows(bare.clone(), false, "--windows").unwrap(),
        bare
    );
    assert_eq!(
        terrain::extract_sim_windows(bare.clone(), true, "--file").unwrap(),
        bare
    );

    let fixture = json!({
        "schema_version": 1,
        "scale": 1.0,
        "windows": [{"id": 2, "pid": 9, "rect": {"x": 1, "y": 2, "w": 30, "h": 40}, "category": "工作"}]
    });
    assert_eq!(
        terrain::extract_sim_windows(fixture.clone(), true, "--file").unwrap(),
        fixture["windows"]
    );
    let err_flag = terrain::extract_sim_windows(fixture, false, "--windows").unwrap_err();
    assert_eq!(err_flag.kind(), io::ErrorKind::InvalidInput);
    assert!(err_flag.to_string().contains("数组"), "{err_flag}");

    for bad in [
        json!({}),
        json!({"windows": null}),
        json!({"windows": "nope"}),
        json!({"windows": 123}),
        json!("str"),
    ] {
        let err = terrain::extract_sim_windows(bad.clone(), true, "--file").unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidInput, "{bad}");
        assert!(
            err.to_string().contains("windows") || err.to_string().contains("数组"),
            "{err}"
        );
    }
}

#[test]
fn dump_terrain_parse_out_and_emit_contract() {
    assert_eq!(terrain::parse_out_path(None).unwrap(), None);
    assert_eq!(terrain::parse_out_path(Some("-")).unwrap(), None);
    assert_eq!(
        terrain::parse_out_path(Some("scene.json")).unwrap(),
        Some("scene.json")
    );
    for blank in ["", " ", "\t\n"] {
        let err = terrain::parse_out_path(Some(blank)).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidInput, "{blank:?}");
    }

    // 实例未运行返回退出码 4；--json 时输出单行 JSON。
    let (code_txt, out_txt) = terrain::emit_dump(
        Err(io::Error::new(io::ErrorKind::NotFound, "no pipe")),
        None,
        false,
    );
    assert_eq!(code_txt, EXIT_NOT_RUNNING);
    assert!(out_txt.is_none());
    let (code_json, out_json) = terrain::emit_dump(
        Err(io::Error::new(io::ErrorKind::NotFound, "no pipe")),
        None,
        true,
    );
    assert_eq!(code_json, EXIT_NOT_RUNNING);
    let err_line = out_json.unwrap();
    assert!(!err_line.contains('\n'), "{err_line}");
    assert_eq!(
        serde_json::from_str::<Value>(&err_line).unwrap()["ok"],
        false
    );

    // stdout 输出：剔除传输字段 ok，输出单行紧凑 JSON。
    let reply = json!({
        "ok": true,
        "schema_version": 1,
        "source": "live",
        "scale": 1.0,
        "dpi": 96,
        "monitor": 0,
        "work": {"x": 0, "y": 0, "w": 1920, "h": 1040},
        "monitors": [{"bounds": {"x": 0, "y": 0, "w": 1920, "h": 1080}, "work": {"x": 0, "y": 0, "w": 1920, "h": 1040}, "primary": true}],
        "windows": [{"id": 7, "pid": 42, "rect": {"x": 10, "y": 20, "w": 300, "h": 200}, "minimized": false, "fullscreen": false, "category": "工作"}],
        "total_windows": 2,
        "truncated": true
    });
    let (code, stdout) = terrain::emit_dump(Ok(reply.clone()), None, true);
    assert_eq!(code, 0);
    let line = stdout.unwrap();
    assert!(!line.contains('\n'), "{line}");
    let parsed: Value = serde_json::from_str(&line).unwrap();
    assert!(
        parsed.get("ok").is_none(),
        "fixture 不应带传输字段 ok: {line}"
    );
    assert_eq!(parsed["windows"].as_array().unwrap().len(), 1);

    // 写文件：文件内容为纯 fixture 且可被 load_sim_windows_json + extract_sim_windows 读回；
    // --json 时 stdout 仅一行摘要 JSON，且路径不会写入 fixture 文件本体。
    let dir = std::env::temp_dir().join(format!("voocat-dump-terrain-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let target = dir.join("secret-local-name-fixture.json");
    let target_str = target.to_str().unwrap();

    let (code_f, summary_j) = terrain::emit_dump(Ok(reply.clone()), Some(target_str), true);
    assert_eq!(code_f, 0);
    let summary_line = summary_j.unwrap();
    assert!(!summary_line.contains('\n'), "{summary_line}");
    let summary: Value = serde_json::from_str(&summary_line).unwrap();
    assert_eq!(summary["ok"], true);
    assert_eq!(summary["windows"], 1);
    assert_eq!(summary["truncated"], true);
    assert!(
        summary["path"]
            .as_str()
            .unwrap()
            .contains("secret-local-name-fixture.json")
    );

    let (label, raw) = load_sim_windows_json(Some(target_str), None).unwrap();
    assert_eq!(label, "--file");
    assert!(
        !raw.contains("secret-local-name"),
        "fixture 本体不得泄露输出路径"
    );
    assert_eq!(raw.trim_end_matches('\n').matches('\n').count(), 0);
    let file_val: Value = serde_json::from_str(&raw).unwrap();
    assert!(file_val.get("ok").is_none());
    let extracted = terrain::extract_sim_windows(file_val, true, "--file").unwrap();
    assert_eq!(extracted.as_array().unwrap().len(), 1);

    let (code_t, summary_t) = terrain::emit_dump(Ok(reply.clone()), Some(target_str), false);
    assert_eq!(code_t, 0);
    assert!(summary_t.unwrap().contains("已截断"));

    // 父目录不存在导致写盘 NotFound：必须返回运行失败 1，不得误报实例未运行 4。
    let missing_target = dir.join("no-such-dir").join("out.json");
    let (code_err, _) =
        terrain::emit_dump(Ok(reply), Some(missing_target.to_str().unwrap()), false);
    assert_eq!(code_err, 1);

    // 缺少 windows 字段的畸形回复返回运行失败 1。
    let (code_bad, _) = terrain::emit_dump(Ok(json!({"ok": true})), None, false);
    assert_eq!(code_bad, 1);

    let _ = std::fs::remove_dir_all(&dir);
}
