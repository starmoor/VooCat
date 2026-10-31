//! 数据目录自动迁移、并发锁与路径边界单元测试。

use super::*;
use std::sync::atomic::{AtomicU64, Ordering};

struct TempRoot(PathBuf);

impl TempRoot {
    fn new(tag: &str) -> Self {
        static CNT: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "voocat-datadir-{tag}-{}-{}",
            std::process::id(),
            CNT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for TempRoot {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn seed_legacy(legacy: &Path) {
    for sub in ["config", "fonts", "instances/cat-1", "mods"] {
        fs::create_dir_all(legacy.join(sub)).unwrap();
    }
    fs::write(legacy.join("config/settings.toml"), "volume = 60\n").unwrap();
    fs::write(legacy.join("fonts/PingFang.ttc"), b"font-bytes").unwrap();
    fs::write(legacy.join("instances/cat-1/profile.json"), "{}").unwrap();
}

fn mk_res(
    root: &Path,
    target: &Path,
    legacy: &Path,
    source: DataDirSource,
    ptr: bool,
) -> ResolvedDataDir {
    ResolvedDataDir {
        dirs: AppDirs {
            home: target.to_path_buf(),
        },
        source,
        exe_dir: Some(root.to_path_buf()),
        legacy: Some(legacy.to_path_buf()),
        pointer_present: ptr,
        notes: Vec::new(),
    }
}

#[test]
fn migrate_moves_known_entries_including_fonts_when_target_empty() {
    let root = TempRoot::new("move");
    let (legacy, target) = (root.0.join("legacy"), root.0.join("data"));
    seed_legacy(&legacy);
    fs::create_dir_all(&target).unwrap();
    let rep = migrate_if_needed(&mk_res(
        &root.0,
        &target,
        &legacy,
        DataDirSource::Portable,
        false,
    ));
    assert!(rep.attempted && rep.errors.is_empty(), "{:?}", rep.errors);
    assert_eq!(rep.moved, vec!["config", "instances", "fonts"]);
    assert_eq!(
        fs::read_to_string(target.join("config/settings.toml")).unwrap(),
        "volume = 60\n"
    );
    assert_eq!(
        fs::read(target.join("fonts/PingFang.ttc")).unwrap(),
        b"font-bytes"
    );
    assert!(!legacy.join("config").exists() && !legacy.join("fonts").exists());
    assert!(legacy.join("mods").exists());
}

#[test]
fn migrate_skips_when_non_empty_env_pointer_or_overlap() {
    let root = TempRoot::new("skip");
    let (legacy, target) = (root.0.join("legacy"), root.0.join("data"));
    seed_legacy(&legacy);
    for (src, ptr) in [(DataDirSource::Env, false), (DataDirSource::Portable, true)] {
        assert!(!migrate_if_needed(&mk_res(&root.0, &target, &legacy, src, ptr)).attempted);
    }
    fs::create_dir_all(target.join("config")).unwrap();
    fs::write(target.join("config/settings.toml"), "volume = 99\n").unwrap();
    let res = mk_res(&root.0, &target, &legacy, DataDirSource::Portable, false);
    assert!(!migrate_if_needed(&res).attempted);
    assert_eq!(
        fs::read_to_string(target.join("config/settings.toml")).unwrap(),
        "volume = 99\n"
    );
    assert!(legacy.join("config/settings.toml").exists());

    // 4. 目标位于旧目录内部时不迁移。
    let nested = legacy.join("sub-data");
    let rep = migrate_with_rename(&legacy, &nested, |s, d| fs::rename(s, d));
    assert!(!rep.attempted);
    assert!(!rep.errors.is_empty());
}

#[test]
fn migrate_cross_device_copy_cleans_source_and_preserves_on_error() {
    let root = TempRoot::new("copy");
    let legacy = root.0.join("legacy");
    let target = root.0.join("data");
    seed_legacy(&legacy);

    // 模拟跨盘 rename 失败，全部复制成功后清理源。
    let rep = migrate_with_rename(&legacy, &target, |_, _| {
        Err(io::Error::other("cross-device"))
    });
    assert!(rep.attempted);
    assert!(rep.errors.is_empty(), "{:?}", rep.errors);
    assert_eq!(rep.copied, vec!["config", "instances", "fonts"]);
    assert!(rep.source_cleaned);
    assert!(!legacy.join("config").exists());
    assert_eq!(
        fs::read(target.join("fonts/PingFang.ttc")).unwrap(),
        b"font-bytes"
    );

    // 目标文件冲突时绝不覆盖，且保留源文件。
    let legacy2 = root.0.join("legacy2");
    let target2 = root.0.join("data2");
    fs::create_dir_all(legacy2.join("config")).unwrap();
    fs::create_dir_all(target2.join("config")).unwrap();
    fs::write(legacy2.join("config/settings.toml"), "old").unwrap();
    fs::write(legacy2.join("config/extra.toml"), "new").unwrap();
    fs::write(target2.join("config/settings.toml"), "keep").unwrap();
    let mut r2 = MigrationReport::default();
    copy_tree_no_overwrite(&legacy2.join("config"), &target2.join("config"), &mut r2);
    assert_eq!(r2.skipped, 1);
    assert_eq!(
        fs::read_to_string(target2.join("config/settings.toml")).unwrap(),
        "keep"
    );
    assert_eq!(
        fs::read_to_string(target2.join("config/extra.toml")).unwrap(),
        "new"
    );
    assert_eq!(
        fs::read_to_string(legacy2.join("config/settings.toml")).unwrap(),
        "old"
    );

    // 模拟单文件复制遇到目录冲突（目标为文件而源为目录）时保留全部源目录。
    let legacy3 = root.0.join("legacy3");
    let target3 = root.0.join("data3");
    fs::create_dir_all(legacy3.join("config/sub")).unwrap();
    fs::write(legacy3.join("config/sub/a.txt"), "a").unwrap();
    let rep3 = migrate_with_rename(&legacy3, &target3, |_, dst| {
        // 在 rename 失败瞬间制造同名文件阻断目标写入。
        fs::create_dir_all(dst).unwrap();
        fs::write(dst.join("sub"), "blocker").unwrap();
        Err(io::Error::other("cross-device"))
    });
    assert!(!rep3.errors.is_empty());
    assert!(!rep3.source_cleaned);
    assert!(legacy3.join("config/sub/a.txt").exists());
    assert_eq!(
        fs::read_to_string(target3.join("config/sub")).unwrap(),
        "blocker"
    );
}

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
