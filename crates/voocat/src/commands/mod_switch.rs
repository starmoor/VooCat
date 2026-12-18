//! mod 的停用、启用与卸载：在 mods 目录里放或拿走记号文件，或安全移除外部 mod 目录，再让运行中的实例重载。
//! 停用与启用对盘上与内置 mod 通用；卸载仅允许移除合法外部 mod 目录，并清理已知启用记录与残留停用标记。

use std::{fs, io, path::Path};

use serde_json::json;

use crate::cli::Opts;

fn switch(id: Option<&str>, disable: bool, opts: &Opts, json: bool) -> io::Result<i32> {
    let Some(id) = id else {
        return Err(crate::cli::usage(if disable {
            "mod disable 要给一个 mod 的 id".to_string()
        } else {
            "mod enable 要给一个 mod 的 id".to_string()
        }));
    };
    let dirs = whisker_core::paths::AppDirs::detect()?;
    let mods = dirs.mods_dir();
    // id 不合规的是用法错误，不让它在 mods 目录外建文件。
    whisker_mod::ModHost::set_disabled(&mods, id, disable)?;
    let value = json!({"ok": true, "id": id, "disabled": disable});
    let (value, hint) =
        crate::commands::pack::note_notify(value, &crate::commands::pack::notify_running(opts));
    if json {
        println!("{value}");
    } else if disable {
        println!("已停用 {id}，{hint}");
    } else {
        println!("已启用 {id}，{hint}");
    }
    Ok(0)
}

fn validate_remove_id(id: &str) -> io::Result<()> {
    if !whisker_mod::manifest::is_safe_id(id) {
        return Err(crate::cli::usage(format!("mod remove 的 id 不合规：{id}")));
    }
    if crate::builtin::all().iter().any(|b| b.id == id) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!("{id} 是内置 mod，不能卸载；如需停用请用 voocat mod disable {id}"),
        ));
    }
    Ok(())
}

/// 从指定 `mods_dir` 安全卸载外部 mod，先校验 id 与真实目录，再清理已知启用记录、删除目录并移除残留停用标记。
pub(crate) fn remove_from(mods_dir: &Path, id: &str) -> io::Result<()> {
    validate_remove_id(id)?;
    let target = mods_dir.join(id);
    let meta = fs::symlink_metadata(&target).map_err(|e| {
        if e.kind() == io::ErrorKind::NotFound {
            io::Error::new(io::ErrorKind::NotFound, format!("找不到外部 mod：{id}"))
        } else {
            io::Error::new(e.kind(), format!("读取 {} 失败：{e}", target.display()))
        }
    })?;
    if meta.file_type().is_symlink() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("{} 是符号链接，拒绝卸载", target.display()),
        ));
    }
    if !meta.file_type().is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("{} 不是 mod 目录，拒绝卸载", target.display()),
        ));
    }
    // 先移除已知启用记录，避免删除瞬间并发重载误报“已启用外部 mod 丢失”。
    whisker_mod::ModHost::forget_known_enabled(mods_dir, id)
        .map_err(|e| io::Error::new(e.kind(), format!("清理已知启用记录失败：{e}")))?;
    fs::remove_dir_all(&target)
        .map_err(|e| io::Error::new(e.kind(), format!("删除 {} 失败：{e}", target.display())))?;
    whisker_mod::ModHost::set_disabled(mods_dir, id, false)
        .map_err(|e| io::Error::new(e.kind(), format!("清理停用标记失败：{e}")))?;
    Ok(())
}

/// `voocat mod disable <id>`：停用一个 mod。实例在跑的话顺手让它重载。
pub fn disable(id: Option<&str>, opts: &Opts, json: bool) -> io::Result<i32> {
    switch(id, true, opts, json)
}

/// `voocat mod enable <id>`：恢复一个停用着的 mod。
pub fn enable(id: Option<&str>, opts: &Opts, json: bool) -> io::Result<i32> {
    switch(id, false, opts, json)
}

/// `voocat mod remove <id>`：卸载一个外部 mod 并清理状态记录。实例在跑的话顺手让它重载。
pub fn remove(id: Option<&str>, opts: &Opts, json: bool) -> io::Result<i32> {
    let Some(id) = id else {
        return Err(crate::cli::usage(
            "mod remove 要给一个 mod 的 id".to_string(),
        ));
    };
    validate_remove_id(id)?;
    let dirs = whisker_core::paths::AppDirs::detect()?;
    let mods = dirs.mods_dir();
    remove_from(&mods, id)?;
    let value = json!({"ok": true, "id": id, "removed": true});
    let (value, hint) =
        crate::commands::pack::note_notify(value, &crate::commands::pack::notify_running(opts));
    if json {
        println!("{value}");
    } else {
        println!("已卸载 {id}，{hint}");
    }
    Ok(0)
}

#[cfg(test)]
mod tests {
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
}
