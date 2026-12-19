//! 数据目录自动迁移、并发锁与路径边界单元测试。

use super::*;
use std::sync::atomic::{AtomicU64, Ordering};

mod edge_cases;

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
