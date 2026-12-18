//! 排障快照脱敏与环境变量隔离单元测试。

use super::*;

fn temp_dirs(tag: &str) -> (PathBuf, AppDirs) {
    let root = std::env::temp_dir().join(format!(
        "voocat-doctor-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos())
    ));
    let _ = fs::remove_dir_all(&root);
    let dirs = AppDirs { home: root.clone() };
    (root, dirs)
}

fn file_key_only(raw: &crate::llm_config::LlmConfig) -> bool {
    raw.api_key.as_deref().is_some_and(|k| !k.trim().is_empty())
}

#[test]
fn empty_directory_produces_valid_report_without_panicking() {
    let (root, dirs) = temp_dirs("empty-no-env");
    let report = collect_doctor_report_with(&dirs, None, file_key_only);
    assert_eq!(report.version, env!("CARGO_PKG_VERSION"));
    assert_eq!(report.os, std::env::consts::OS);
    assert_eq!(report.arch, std::env::consts::ARCH);
    assert!(!report.llm.configured);
    assert!(report.llm.enabled);
    assert_eq!(report.counts.reminders, 0);
    assert_eq!(report.counts.memory_notes, 0);
    assert_eq!(report.counts.usage_log_days, 0);
    assert!(report.recent_log_tail.is_empty());
    assert!(report.latest_crash_tail.is_none());
    let json = serde_json::to_string(&report).expect("json serialize");
    assert!(!json.contains('\n'));
    assert!(json.contains("\"latest_crash_tail\":null"));
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn empty_directory_reports_configured_when_only_env_key_exists() {
    let (root, dirs) = temp_dirs("empty-env-only");
    let report = collect_doctor_report_with(&dirs, None, |_| true);
    assert!(report.llm.configured);
    assert!(report.llm.enabled);
    assert!(report.llm.provider.is_none());
    assert!(report.llm.model.is_none());
    assert!(report.llm.base_url.is_none());
    let json = render_report(&report, true).expect("json serialize");
    assert!(!json.contains('\n'));
    assert!(json.contains("\"configured\":true"));
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn redacts_secrets_paths_and_omits_memory_and_reminder_text() {
    let (root, dirs) = temp_dirs("redact");
    fs::create_dir_all(dirs.config_dir()).unwrap();
    fs::create_dir_all(dirs.instance_logs_dir("default")).unwrap();
    fs::create_dir_all(dirs.home.join("logs")).unwrap();
    fs::create_dir_all(dirs.mods_dir().join("custom-cat")).unwrap();
    fs::create_dir_all(dirs.shared_dir()).unwrap();
    fs::write(
        dirs.mods_dir()
            .join(format!("default-lines{}", whisker_mod::DISABLED_SUFFIX)),
        "",
    )
    .unwrap();

    let fake_url = concat!(
        "http",
        "s://alice:topsecret@",
        "127.0.0.1:8443/v1/chat?token=Bearer+secret"
    );
    let llm_toml = format!(
        "enabled = true\nprovider = \"custom\"\nmodel = \"test-model\"\napi_key = \"sk-123456\"\nbase_url = \"{fake_url}\"\n"
    );
    fs::write(dirs.config_dir().join("llm.toml"), llm_toml).unwrap();
    fs::write(
        dirs.config_dir().join("reminders.json"),
        r#"[{"id":"r1","text":"绝密提醒内容-不要泄露","every_ms":1800000,"from":null,"to":null}]"#,
    )
    .unwrap();
    fs::write(
        dirs.instance_dir("default").join("profile.json"),
        r#"{"version":2,"saved_at":1,"pos":[0,0],"nest":[0,0],"needs":[10,10,10,10,80],"water_mark":null,"morning_done":null,"memory":["主人私人记忆原文-绝不输出","另一条私密记忆"]}"#,
    )
    .unwrap();
    fs::write(
        dirs.shared_dir().join("usage-2026-12-17.jsonl"),
        "{\"ts\":1}\n",
    )
    .unwrap();

    let mut log_lines = Vec::new();
    for idx in 1..=25 {
        log_lines.push(format!(
            "line {idx}: key=sk-123456 auth=Bearer secret api_key=my_raw_secret win=C:\\Users\\alice\\AppData\\VooCat mac=/Users/bob/Library/VooCat"
        ));
    }
    fs::write(
        dirs.instance_logs_dir("default").join("2026-12-17.log"),
        log_lines.join("\n"),
    )
    .unwrap();
    fs::write(
        dirs.home.join("logs").join("crash-20261217-010000.log"),
        "panic at C:\\Users\\alice\\src\\main.rs with Bearer secret and sk-123456\n",
    )
    .unwrap();

    let report = collect_doctor_report_with(&dirs, Some("default"), file_key_only);
    assert!(report.llm.configured);
    assert_eq!(
        report.llm.base_url.as_deref(),
        Some(concat!("http", "s://127.0.0.1:8443"))
    );
    assert_eq!(report.counts.reminders, 1);
    assert_eq!(report.counts.memory_notes, 2);
    assert_eq!(report.counts.usage_log_days, 1);
    assert_eq!(report.recent_log_tail.len(), TAIL_LIMIT);
    assert!(report.latest_crash_tail.is_some());
    assert!(
        report
            .mods
            .iter()
            .any(|m| m.id == "custom-cat" && m.status == "enabled")
    );
    assert!(
        report
            .mods
            .iter()
            .any(|m| m.id == "default-lines" && m.status == "disabled")
    );

    let json = render_report(&report, true).expect("json serialize");
    let human = render_report(&report, false).expect("human render");
    assert!(!json.contains('\n'), "JSON 必须为单行");
    assert!(human.contains("VooCat Doctor v"));
    for forbidden in [
        "sk-123456",
        "Bearer secret",
        "my_raw_secret",
        "topsecret",
        "api_key",
        "C:\\Users\\alice",
        "alice",
        "/Users/bob",
        "bob",
        "绝密提醒内容",
        "主人私人记忆原文",
        "另一条私密记忆",
    ] {
        assert!(!json.contains(forbidden), "JSON 泄露敏感片段 `{forbidden}`");
        assert!(!human.contains(forbidden), "文本泄露敏感片段 `{forbidden}`");
    }

    let out_file = root.join("nested").join("doctor.json");
    write_output(&json, Some(out_file.to_str().unwrap())).expect("atomic write");
    let saved = fs::read_to_string(&out_file).unwrap();
    assert_eq!(saved.trim_end(), json);

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn doctor_json_redacts_fake_secrets_and_survives_missing_config_and_logs() {
    // 1. 仅创建空根目录（缺失 config 与 logs 子目录）时，仍输出合法单行 JSON。
    let (missing_root, missing_dirs) = temp_dirs("missing-subdirs");
    fs::create_dir_all(&missing_root).unwrap();
    let missing_report = collect_doctor_report_with(&missing_dirs, Some("cat-9"), file_key_only);
    let missing_json = render_report(&missing_report, true).expect("json serialize");
    let parsed_missing: serde_json::Value =
        serde_json::from_str(&missing_json).expect("valid json");
    assert_eq!(parsed_missing["llm"]["configured"], false);
    assert_eq!(parsed_missing["recent_log_tail"], serde_json::json!([]));
    assert!(parsed_missing["latest_crash_tail"].is_null());
    let _ = fs::remove_dir_all(&missing_root);

    // 2. 存在伪造 sk-... / Bearer ... / api_key = "..." 时，JSON 输出中绝不泄露原文。
    let (root, dirs) = temp_dirs("fake-secrets-json");
    fs::create_dir_all(dirs.config_dir()).unwrap();
    fs::create_dir_all(dirs.instance_logs_dir("cat-1")).unwrap();
    fs::write(
        dirs.config_dir().join("llm.toml"),
        "enabled = true\nprovider = \"glm\"\nmodel = \"glm-test\"\napi_key = \"fake-toml-key\"\n",
    )
    .unwrap();
    fs::write(
        dirs.instance_logs_dir("cat-1").join("2026-12-18.log"),
        "err sk-fake987654321 auth=Bearer fake-bearer-token api_key = \"fake-toml-key\"\n",
    )
    .unwrap();

    let report = collect_doctor_report_with(&dirs, Some("cat-1"), file_key_only);
    let json = render_report(&report, true).expect("json serialize");
    let parsed: serde_json::Value = serde_json::from_str(&json).expect("valid json");
    assert_eq!(parsed["llm"]["configured"], true);
    assert_eq!(parsed["llm"]["provider"], "glm");
    assert_eq!(parsed["llm"]["model"], "glm-test");
    for secret in ["sk-fake987654321", "fake-bearer-token", "fake-toml-key"] {
        assert!(!json.contains(secret), "JSON 泄露伪造密钥 `{secret}`");
    }
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn redact_line_handles_utf8_and_edge_boundaries() {
    assert_eq!(redact::redact_line(""), "");
    assert_eq!(redact::redact_line("你好世界🐱🚀"), "你好世界🐱🚀");

    // 大写 "Bearer " 长度 >= 8 字节时先由 crash::sanitize_payload 整段掩码；
    // 小写 "bearer " 走 doctor::redact_bearer，在中文字符边界处精准停下。
    assert_eq!(
        redact::redact_line("auth=Bearer abc中文"),
        "auth=Bearer ***"
    );
    assert_eq!(
        redact::redact_line("auth=bearer abc中文"),
        "auth=Bearer <redacted>中文"
    );
    assert_eq!(redact::redact_line("auth=Bearer "), "auth=Bearer ");
    assert_eq!(redact::redact_line("key=sk-123"), "key=sk-123");
    assert_eq!(
        redact::redact_line("key=sk-abcd中文"),
        "key=sk-<redacted>中文"
    );
    assert_eq!(redact::redact_line("api_key=秘密,ok"), "<redacted>,ok");
    assert_eq!(redact::redact_line("api_key=\"秘密值\""), "<redacted>");

    assert_eq!(
        redact::redact_line(r"C:\Users\张三\app"),
        r"<USER_HOME>\app"
    );
    assert_eq!(redact::redact_line("/Users/张三/app"), "<USER_HOME>/app");
    assert_eq!(redact::redact_line("/home/李四/data"), "<USER_HOME>/data");
    assert_eq!(redact::redact_line("/users/"), "/users/");
}
