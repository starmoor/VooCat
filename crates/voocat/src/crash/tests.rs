//! 崩溃报告脱敏、落盘、损坏配置隔离与过期文件清理的单元测试。

use super::*;

fn temp_dirs(tag: &str) -> AppDirs {
    let dir = std::env::temp_dir().join(format!("voocat-crash-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let dirs = AppDirs { home: dir };
    dirs.ensure().unwrap();
    dirs
}

#[test]
fn sanitize_payload_escapes_newlines_redacts_secrets_and_truncates() {
    let long = "x".repeat(MAX_PAYLOAD_CHARS + 50);
    let truncated = sanitize_payload(&long, MAX_PAYLOAD_CHARS);
    assert!(truncated.ends_with("...(truncated)"));
    assert!(truncated.chars().count() < long.chars().count());

    let dirty = "err\nfake: header\rkey=sk-1234567890abcdef auth=Bearer secretToken123";
    let clean = sanitize_payload(dirty, MAX_PAYLOAD_CHARS);
    assert!(!clean.contains('\n') && !clean.contains('\r'));
    assert!(clean.contains("sk-***"));
    assert!(!clean.contains("1234567890abcdef"));
    assert!(clean.contains("Bearer ***"));
    assert!(!clean.contains("secretToken123"));

    let body = format_crash_report(
        "0.1.0",
        1_700_000_000_000,
        42,
        "main",
        Some("src/main.rs:10:5"),
        "boom",
    );
    assert!(body.contains("version: 0.1.0"));
    assert!(body.contains("pid: 42"));
    assert!(body.contains("thread: main"));
    assert!(body.contains("location: src/main.rs:10:5"));
    assert!(body.contains("message: boom"));
}

#[test]
fn write_crash_file_avoids_same_ms_collision() {
    let dirs = temp_dirs("write");
    let logs = dirs.home.join("logs");
    let p1 = write_crash_file(&logs, 12345, 99, "report 1").unwrap();
    let p2 = write_crash_file(&logs, 12345, 99, "report 2").unwrap();
    assert_ne!(p1, p2);
    assert_eq!(fs::read_to_string(&p1).unwrap(), "report 1");
    assert_eq!(fs::read_to_string(&p2).unwrap(), "report 2");
    let _ = fs::remove_dir_all(&dirs.home);
}

#[test]
fn quarantine_broken_keeps_multiple_backups() {
    let dirs = temp_dirs("quarantine");
    let cfg = dirs.config_dir().join("settings.toml");
    fs::write(&cfg, "bad 1").unwrap();
    let msg1 = quarantine_broken(&cfg);
    assert!(msg1.contains("settings.toml.broken."), "{msg1}");
    assert!(!cfg.exists());

    fs::write(&cfg, "bad 2").unwrap();
    let msg2 = quarantine_broken(&cfg);
    assert!(msg2.contains("settings.toml.broken."), "{msg2}");
    assert_ne!(msg1, msg2);
    let _ = fs::remove_dir_all(&dirs.home);
}

#[test]
fn cleanup_stale_files_prunes_only_matching_old_files() {
    let dirs = temp_dirs("cleanup");
    let global_logs = dirs.home.join("logs");
    let inst_logs = dirs.instance_logs_dir("cat-1");
    fs::create_dir_all(&global_logs).unwrap();
    fs::create_dir_all(&inst_logs).unwrap();

    let old_crash = global_logs.join("crash-1-1-0.log");
    let old_daily = inst_logs.join("2025-01-01.log");
    let custom_log = inst_logs.join("custom-notes.log");
    let old_tmp = dirs.config_dir().join("settings.tmp-1-0");
    let user_tmp_like = dirs.config_dir().join("notes.tmp-backup.toml");
    let keep_cfg = dirs.config_dir().join("settings.toml");
    fs::write(&old_crash, "old").unwrap();
    fs::write(&old_daily, "old").unwrap();
    fs::write(&custom_log, "keep").unwrap();
    fs::write(&old_tmp, "tmp").unwrap();
    fs::write(&user_tmp_like, "keep").unwrap();
    fs::write(&keep_cfg, "volume = 80\n").unwrap();

    // 模拟 31 天后的“现在”，仅过期匹配文件被清理，自定义日志和类似命名文件保留。
    let future = SystemTime::now() + Duration::from_secs(31 * 86_400);
    let report = cleanup_stale_files(&dirs, "cat-1", future);
    assert_eq!(report.removed_crashes, 1);
    assert_eq!(report.removed_logs, 1);
    assert_eq!(report.removed_temps, 1);
    assert!(!old_crash.exists());
    assert!(!old_daily.exists());
    assert!(!old_tmp.exists());
    assert!(custom_log.exists());
    assert!(user_tmp_like.exists());
    assert!(keep_cfg.exists());

    // 刚写的新文件在当前时刻不会被误删。
    let fresh_crash = global_logs.join("crash-2-1-0.log");
    let fresh_tmp = dirs.config_dir().join("llm.tmp-1-1");
    fs::write(&fresh_crash, "new").unwrap();
    fs::write(&fresh_tmp, "new").unwrap();
    let report_now = cleanup_stale_files(&dirs, "cat-1", SystemTime::now());
    assert_eq!(report_now.total(), 0);
    assert!(fresh_crash.exists());
    assert!(fresh_tmp.exists());

    let _ = fs::remove_dir_all(&dirs.home);
}

#[test]
fn redact_secrets_masks_userinfo_and_zhipu_keys() {
    let scheme = "https";
    let zhipu = "0123456789abcdef0123.AbCd_EfG-9";
    let raw = format!("{scheme}://alice:s3cr3t@api.example.com/v1 err key={zhipu} ok=1");
    let got = sanitize_payload(&raw, 400);
    assert!(!got.contains("alice"), "{got}");
    assert!(!got.contains("s3cr3t"), "{got}");
    assert!(!got.contains(zhipu), "{got}");
    assert!(got.contains("***@api.example.com/v1"), "{got}");
    assert!(got.contains("key=***"), "{got}");
    assert!(got.contains("ok=1"), "{got}");
}
