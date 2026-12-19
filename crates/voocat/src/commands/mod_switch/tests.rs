//! `commands::mod_switch` 单元测试：校验 id 防护、内置 mod 拒卸、符号链接防护与状态记录清理。

use std::{
    path::PathBuf,
    rc::Rc,
    sync::atomic::{AtomicU64, Ordering},
};

use super::*;

fn temp_dir(tag: &str) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!(
        "voocat-mod-remove-{tag}-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn write_minimal_mod(root: &Path, id: &str) {
    let dir = root.join(id);
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("mod.toml"),
        format!("id = \"{id}\"\nname = \"测试 {id}\"\nversion = \"0.1.0\"\n"),
    )
    .unwrap();
    fs::write(dir.join("init.lua"), "-- empty\n").unwrap();
}

fn host_fns() -> Rc<whisker_mod::HostFns> {
    Rc::new(whisker_mod::HostFns {
        state: Rc::new(|| json!({})),
        now_ms: Rc::new(|| 0),
    })
}

#[test]
fn an_id_is_required_and_checked_before_touching_the_mods_dir() {
    let opts = crate::cli::Opts::parse(&[], &[], &[]).unwrap();
    for run in [
        disable as fn(Option<&str>, &Opts, bool) -> io::Result<i32>,
        enable,
        remove,
    ] {
        let error = run(None, &opts, false).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
        // 会爬出 mods 目录的 id 是用法错误，不会去建记号文件，也不会去连实例。
        let error = run(Some("../escape"), &opts, false).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput, "{error}");
    }
}

#[test]
fn remove_rejects_bad_ids_missing_non_dir_and_builtin_mods() {
    let base = temp_dir("guards");
    let root = base.join("mods");
    let escape = base.join("escape");
    fs::create_dir_all(&root).unwrap();
    fs::create_dir_all(&escape).unwrap();
    fs::write(escape.join("keep.txt"), "safe").unwrap();

    for bad in [
        "",
        "a",
        "..",
        "../escape",
        "a/b",
        "a\\b",
        "/tmp/x",
        "Bad_Id",
    ] {
        let err = remove_from(&root, bad).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidInput, "{bad}: {err}");
    }
    assert!(escape.join("keep.txt").is_file());

    // 不存在的 mod 返回 NotFound。
    let missing = remove_from(&root, "ghost-mod").unwrap_err();
    assert_eq!(missing.kind(), io::ErrorKind::NotFound, "{missing}");

    // 普通文件拒绝删除。
    let plain = root.join("plain-file");
    fs::write(&plain, "not a dir").unwrap();
    let file_err = remove_from(&root, "plain-file").unwrap_err();
    assert_eq!(file_err.kind(), io::ErrorKind::InvalidData, "{file_err}");
    assert!(plain.is_file());

    // 内置 mod 拒绝卸载且不触碰文件系统（即使存在同名目录或根目录不存在）。
    let nonexistent_root = base.join("never-created");
    for bundled in crate::builtin::all() {
        let err = remove_from(&nonexistent_root, bundled.id).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::PermissionDenied, "{err}");
        assert!(err.to_string().contains("内置"), "{err}");
        assert!(!nonexistent_root.exists());

        let shadow = root.join(bundled.id);
        fs::create_dir_all(&shadow).unwrap();
        let err = remove_from(&root, bundled.id).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::PermissionDenied, "{err}");
        assert!(shadow.is_dir());

        let opts = crate::cli::Opts::parse(&[], &[], &[]).unwrap();
        let cli_err = remove(Some(bundled.id), &opts, false).unwrap_err();
        assert_eq!(cli_err.kind(), io::ErrorKind::PermissionDenied, "{cli_err}");
    }

    let _ = fs::remove_dir_all(&base);
}

#[cfg(unix)]
#[test]
fn remove_rejects_symlink_without_following_it() {
    use std::os::unix::fs::symlink;

    let base = temp_dir("symlink");
    let root = base.join("mods");
    let outside = base.join("outside");
    fs::create_dir_all(&root).unwrap();
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("keep.txt"), "safe").unwrap();
    let link = root.join("linked-mod");
    symlink(&outside, &link).unwrap();

    let err = remove_from(&root, "linked-mod").unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::InvalidData, "{err}");
    assert!(err.to_string().contains("符号链接"), "{err}");
    assert!(
        fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert!(outside.join("keep.txt").is_file());

    let _ = fs::remove_dir_all(&base);
}

#[test]
fn remove_deletes_external_mod_and_cleans_known_enabled_and_disabled_marker() {
    let root = temp_dir("happy");
    write_minimal_mod(&root, "alpha");
    write_minimal_mod(&root, "beta");

    let (host, reports) = whisker_mod::ModHost::load(&root, host_fns());
    assert!(reports.iter().all(|r| r.ok), "{reports:?}");
    assert!(host.sync_known_enabled().unwrap().is_empty());

    let known_path = root.join(".known-enabled-mods.json");
    let before = fs::read_to_string(&known_path).unwrap();
    assert!(before.contains("\"alpha\"") && before.contains("\"beta\""));

    whisker_mod::ModHost::set_disabled(&root, "alpha", true).unwrap();
    assert!(root.join("alpha.disabled").is_file());

    remove_from(&root, "alpha").unwrap();

    assert!(fs::symlink_metadata(root.join("alpha")).is_err());
    assert!(!root.join("alpha.disabled").exists());
    assert!(root.join("beta").is_dir());

    let after = fs::read_to_string(&known_path).unwrap();
    assert!(!after.contains("\"alpha\""), "{after}");
    assert!(after.contains("\"beta\""), "{after}");

    let (reloaded, _) = whisker_mod::ModHost::load(&root, host_fns());
    assert!(reloaded.sync_known_enabled().unwrap().is_empty());

    let _ = fs::remove_dir_all(&root);
}

#[cfg(unix)]
#[test]
fn remove_keeps_target_dir_when_forget_known_enabled_fails() {
    use std::os::unix::fs::{PermissionsExt as _, symlink};

    let base = temp_dir("forget-fail");
    let root = base.join("mods");
    fs::create_dir_all(&root).unwrap();
    write_minimal_mod(&root, "guard-mod");
    let outside = base.join("known.json");
    fs::write(&outside, "{\"known\":[\"guard-mod\"]}").unwrap();
    let known = root.join(".known-enabled-mods.json");
    symlink(&outside, &known).unwrap();

    let err = remove_from(&root, "guard-mod").unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::InvalidData, "{err}");
    assert!(err.to_string().contains("清理已知启用记录失败"), "{err}");
    assert!(root.join("guard-mod").join("mod.toml").is_file());
    fs::remove_file(&known).unwrap();

    // 目录只读导致原子写回失败时，同样不得删掉目标目录（root 用户可忽略只读位时跳过）。
    let (host, reports) = whisker_mod::ModHost::load(&root, host_fns());
    assert!(reports.iter().all(|r| r.ok), "{reports:?}");
    assert!(host.sync_known_enabled().unwrap().is_empty());
    fs::set_permissions(&root, fs::Permissions::from_mode(0o555)).unwrap();
    let probe = root.join(".write-probe");
    let readonly_enforced = fs::write(&probe, b"").is_err();
    let _ = fs::remove_file(&probe);
    if readonly_enforced {
        let ro_err = remove_from(&root, "guard-mod").unwrap_err();
        assert!(
            ro_err.to_string().contains("清理已知启用记录失败"),
            "{ro_err}"
        );
        assert!(root.join("guard-mod").join("mod.toml").is_file());
    }
    fs::set_permissions(&root, fs::Permissions::from_mode(0o755)).unwrap();

    let _ = fs::remove_dir_all(&base);
}
