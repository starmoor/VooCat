//! 数据目录指针读写、目录边界跳过、并发迁移锁与路径重叠检测单元测试。

use super::*;

#[test]
fn save_and_pending_pointer_round_trip() {
    let root = TempRoot::new("ptr");
    let exe = root.0.join("bin");
    let cur = exe.join("data");
    let next = root.0.join("custom");
    fs::create_dir_all(&exe).unwrap();
    assert_eq!(pending_pointer(&exe, &cur), None);

    let saved = save_pointer(&exe, &next.to_string_lossy()).unwrap();
    assert_eq!(saved, next);
    assert_eq!(
        pending_pointer(&exe, &cur),
        Some(next.to_string_lossy().into_owned())
    );
    assert_eq!(pending_pointer(&exe, &next), None);

    assert!(save_pointer(&exe, "  \n ").is_err());
    assert!(save_pointer(&exe, "a\nb").is_err());
    let file = root.0.join("not-a-dir");
    fs::write(&file, "x").unwrap();
    assert!(save_pointer(&exe, &file.to_string_lossy()).is_err());

    // 4096 字节正文加尾部换行会超 MAX_POINTER_BYTES，保存阶段须直接拒绝。
    let too_long = "a".repeat(MAX_POINTER_BYTES);
    assert!(save_pointer(&exe, &too_long).is_err());

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let ro = root.0.join("readonly");
        fs::create_dir_all(&ro).unwrap();
        fs::set_permissions(&ro, fs::Permissions::from_mode(0o555)).unwrap();
        if !probe_dir_writable(&ro) {
            let err = save_pointer(&exe, &ro.join("sub").to_string_lossy()).unwrap_err();
            assert_eq!(err.kind(), io::ErrorKind::PermissionDenied);
        }
        fs::set_permissions(&ro, fs::Permissions::from_mode(0o755)).unwrap();
    }
}

#[test]
fn migrate_succeeds_after_dirs_ensure_and_skips_real_or_unknown_entries() {
    let root = TempRoot::new("ensure");
    let (legacy, target) = (root.0.join("legacy"), root.0.join("data"));
    seed_legacy(&legacy);
    let dirs = AppDirs {
        home: target.clone(),
    };
    dirs.ensure().unwrap();
    fs::create_dir_all(target.join("logs")).unwrap();
    let rep = migrate_if_needed(&mk_res(
        &root.0,
        &target,
        &legacy,
        DataDirSource::Portable,
        false,
    ));
    assert!(rep.attempted && rep.errors.is_empty(), "{:?}", rep.errors);
    assert_eq!(
        fs::read_to_string(target.join("config/settings.toml")).unwrap(),
        "volume = 60\n"
    );
    assert!(!root.0.join(MIGRATE_LOCK_FILE).exists());

    // 目标内含未知目录、普通文件或符号链接时严格跳过。
    for kind in ["file", "unknown_dir"] {
        let l = root.0.join(format!("l-{kind}"));
        let t = root.0.join(format!("t-{kind}"));
        seed_legacy(&l);
        fs::create_dir_all(&t).unwrap();
        if kind == "file" {
            fs::write(t.join("keep.txt"), "x").unwrap();
        } else {
            fs::create_dir_all(t.join("custom")).unwrap();
        }
        assert!(!migrate_with_rename(&l, &t, |s, d| fs::rename(s, d)).attempted);
    }
    #[cfg(unix)]
    {
        let (l, t, ext) = (
            root.0.join("l-sym"),
            root.0.join("t-sym"),
            root.0.join("ext-empty"),
        );
        seed_legacy(&l);
        fs::create_dir_all(&t).unwrap();
        fs::create_dir_all(&ext).unwrap();
        std::os::unix::fs::symlink(&ext, t.join("config")).unwrap();
        assert!(!migrate_with_rename(&l, &t, |s, d| fs::rename(s, d)).attempted);
    }
}

#[test]
fn migrate_lock_handles_timeout_stale_cleanup_and_concurrency() {
    let root = TempRoot::new("lock");
    let (legacy, target) = (root.0.join("legacy"), root.0.join("data"));
    seed_legacy(&legacy);
    let lock = root.0.join(MIGRATE_LOCK_FILE);
    fs::write(&lock, "pid=1\n").unwrap();
    let busy = migrate_with_options(
        &legacy,
        &target,
        Duration::from_millis(80),
        Duration::from_secs(30),
        |s, d| fs::rename(s, d),
    );
    assert!(!busy.attempted && busy.errors.iter().any(|e| e.contains("超时")));
    assert!(legacy.join("config").exists());

    // 陈旧锁超时后自动清理并完成迁移。
    thread::sleep(Duration::from_millis(30));
    let ok = migrate_with_options(
        &legacy,
        &target,
        Duration::from_millis(120),
        Duration::from_millis(10),
        |s, d| fs::rename(s, d),
    );
    assert!(ok.attempted && ok.errors.is_empty(), "{:?}", ok.errors);
    assert!(!lock.exists());

    // 并发两实例竞争迁移：仅一个执行，另一个重检后干净跳过。
    let (l2, t2) = (root.0.join("l2"), root.0.join("t2"));
    seed_legacy(&l2);
    let (l2a, t2a) = (l2.clone(), t2.clone());
    let h = thread::spawn(move || migrate_with_rename(&l2a, &t2a, |s, d| fs::rename(s, d)));
    let r1 = migrate_with_rename(&l2, &t2, |s, d| fs::rename(s, d));
    let r2 = h.join().unwrap();
    assert_eq!(usize::from(r1.attempted) + usize::from(r2.attempted), 1);
    assert!(r1.errors.is_empty() && r2.errors.is_empty());
    assert!(t2.join("config/settings.toml").exists());
}

#[test]
fn windows_overlap_lexical_normalize_and_partial_warning() {
    assert!(paths_overlap_windows(r"\\?\C:\", r"\\?\C:\data"));
    assert!(paths_overlap_windows(r"C:\Data\", "c:/data/sub/"));
    assert!(!paths_overlap_windows(r"\\?\C:\", r"\\?\D:\data"));
    assert!(!paths_overlap_windows(r"\\?\C:\data", r"\\?\C:\data2"));

    let root = TempRoot::new("norm");
    let dotdot = root.0.join("missing/../data");
    assert_eq!(
        normalize_best_effort(&dotdot),
        normalize_best_effort(&root.0.join("data"))
    );
    assert!(paths_overlap(&root.0, &dotdot));

    let log_file = root.0.join("start.log");
    let mut logger = Logger::to_file(whisker_core::logging::LogLevel::Info, &log_file).unwrap();
    let res = mk_res(
        &root.0,
        &root.0.join("data"),
        &root.0.join("legacy"),
        DataDirSource::Portable,
        false,
    );
    let rep = MigrationReport {
        attempted: true,
        from: Some(root.0.join("legacy")),
        to: Some(root.0.join("data")),
        moved: vec!["config".into()],
        errors: vec!["fonts 失败".into()],
        ..MigrationReport::default()
    };
    log_startup(&mut logger, &res, &rep);
    drop(logger);
    let text = fs::read_to_string(&log_file).unwrap();
    assert!(text.contains("手动合并"), "{text}");
}
