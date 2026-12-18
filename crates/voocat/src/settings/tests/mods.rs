//! 设置面板 Mod 列表、安全卸载、`.zip` 导入冲突处理与 Token 用量映射单元测试。
//! 子模块导航：导入覆盖冲突与 Token 用量映射测试 `import_and_usage`。

use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use serde_json::json;
use whisker_mod::ModHost;
use whisker_platform::settings::ModAction;

const KNOWN_ENABLED_FILE: &str = ".known-enabled-mods.json";

use crate::settings::mods::{
    ModHostSnapshot, handle_action, list_mods, set_disabled, uninstall, validate_mod_id,
};

fn scratch(tag: &str) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!(
        "voocat-settings-mods-{tag}-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn write_valid_mod(parent: &Path, id: &str, name: &str, version: &str) -> PathBuf {
    let dir = parent.join(id);
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("mod.toml"),
        format!("id = \"{id}\"\nname = \"{name}\"\nversion = \"{version}\"\n"),
    )
    .unwrap();
    fs::write(dir.join("init.lua"), "-- ok\n").unwrap();
    dir
}

#[test]
fn list_mods_covers_bundled_external_disabled_and_failed() {
    let root = scratch("list");
    let mods_dir = root.join("mods");
    fs::create_dir_all(&mods_dir).unwrap();

    write_valid_mod(&mods_dir, "alpha-mod", "阿尔法", "1.0.0");
    write_valid_mod(&mods_dir, "beta-mod", "贝塔", "0.2.0");
    set_disabled(&mods_dir, "beta-mod", true).unwrap();

    let broken = mods_dir.join("broken-mod");
    fs::create_dir_all(&broken).unwrap();
    fs::write(broken.join("mod.toml"), "not valid toml =").unwrap();

    let snapshot = ModHostSnapshot {
        bundled_ids: vec!["default-lines".into()],
        summary: json!({
            "bundled": ["default-lines"],
            "mods": [
                {"id": "default-lines", "name": "默认台词", "version": "1.0.0", "bundled": true}
            ],
            "failed": []
        }),
    };

    let items = list_mods(&mods_dir, &snapshot, crate::builtin::all(), true);
    assert_eq!(items.len(), 4, "{items:?}");
    assert_eq!(items[0].id, "default-lines");
    assert!(items[0].bundled && items[0].enabled && items[0].error.is_none());

    let alpha = items.iter().find(|m| m.id == "alpha-mod").unwrap();
    assert!(!alpha.bundled && alpha.enabled && alpha.error.is_none());
    assert_eq!(alpha.name, "阿尔法");
    assert_eq!(alpha.version, "1.0.0");

    let beta = items.iter().find(|m| m.id == "beta-mod").unwrap();
    assert!(!beta.bundled && !beta.enabled && beta.error.is_none());
    assert_eq!(beta.status_label(), "已停用");

    let broken_item = items.iter().find(|m| m.id == "broken-mod").unwrap();
    assert!(!broken_item.bundled && !broken_item.enabled && broken_item.error.is_some());
    assert_eq!(broken_item.status_label(), "异常");

    // 启用 beta-mod 后应恢复启用态并标记需重载。
    let mut snap = snapshot;
    let (out, dirty) = handle_action(
        &mods_dir,
        &mut snap,
        crate::builtin::all(),
        ModAction::SetDisabled {
            id: "beta-mod".into(),
            disabled: false,
        },
    )
    .unwrap();
    assert!(dirty);
    assert!(
        out.mods
            .iter()
            .find(|m| m.id == "beta-mod")
            .unwrap()
            .enabled
    );

    let (reload_out, reload_dirty) = handle_action(
        &mods_dir,
        &mut snap,
        crate::builtin::all(),
        ModAction::Reload,
    )
    .unwrap();
    assert!(reload_dirty);
    assert!(reload_out.message.contains("1 个异常"));

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn uninstall_rejects_bundled_bad_ids_and_symlink_and_cleans_markers() {
    let root = scratch("uninstall");
    let mods_dir = root.join("mods");
    fs::create_dir_all(&mods_dir).unwrap();
    let bundled = vec!["default-lines".to_string()];

    for bad in ["", "..", "../escape", "a/b", "a\\b", "/abs", "Bad_Id", "x"] {
        assert!(validate_mod_id(bad).is_err(), "应拒绝非法 ID: {bad:?}");
        assert!(uninstall(&mods_dir, bad, &bundled).is_err());
    }
    let bundled_err = uninstall(&mods_dir, "default-lines", &bundled).unwrap_err();
    assert!(bundled_err.contains("内置"), "{bundled_err}");
    assert!(uninstall(&mods_dir, "missing-mod", &bundled).is_err());

    #[cfg(unix)]
    {
        let victim = root.join("victim");
        fs::create_dir_all(&victim).unwrap();
        fs::write(victim.join("keep.txt"), "safe").unwrap();
        std::os::unix::fs::symlink(&victim, mods_dir.join("link-mod")).unwrap();
        let err = uninstall(&mods_dir, "link-mod", &bundled).unwrap_err();
        assert!(err.contains("符号链接"), "{err}");
        assert!(victim.join("keep.txt").exists(), "不得删除符号链接目标目录");
    }

    write_valid_mod(&mods_dir, "alpha-mod", "阿尔法", "1.0.0");
    let (host, reports) = ModHost::load_with(
        mods_dir.clone(),
        std::rc::Rc::new(whisker_mod::HostFns {
            state: std::rc::Rc::new(|| serde_json::Value::Null),
            now_ms: std::rc::Rc::new(|| 0),
        }),
        &[],
    );
    assert!(reports.iter().all(|r| r.ok), "{reports:?}");
    let _ = host.sync_known_enabled().unwrap();
    let known_path = mods_dir.join(KNOWN_ENABLED_FILE);
    assert!(
        fs::read_to_string(&known_path)
            .unwrap()
            .contains("alpha-mod"),
        "卸载前应已登记到已知启用列表"
    );
    set_disabled(&mods_dir, "alpha-mod", true).unwrap();
    assert!(mods_dir.join("alpha-mod.disabled").exists());

    uninstall(&mods_dir, "alpha-mod", &bundled).unwrap();
    assert!(!mods_dir.join("alpha-mod").exists());
    assert!(!mods_dir.join("alpha-mod.disabled").exists());
    if known_path.exists() {
        assert!(
            !fs::read_to_string(&known_path)
                .unwrap()
                .contains("alpha-mod"),
            "卸载后应清理已知启用列表中的记录"
        );
    }

    // 调用方额外注入的 bundled_ids 仍会被拒绝且不删目录。
    let extra_dir = write_valid_mod(&mods_dir, "extra-bundled", "快照内置", "1.0.0");
    let extra_bundled = vec!["default-lines".to_string(), "extra-bundled".to_string()];
    let extra_err = uninstall(&mods_dir, "extra-bundled", &extra_bundled).unwrap_err();
    assert!(extra_err.contains("内置"), "{extra_err}");
    assert!(extra_dir.is_dir());

    // 即使调用方传入空 bundled_ids，底层 remove_from 仍会拦截真内置 Mod。
    let shadow_builtin = write_valid_mod(&mods_dir, "default-lines", "冒充内置", "1.0.0");
    let empty_err = uninstall(&mods_dir, "default-lines", &[]).unwrap_err();
    assert!(empty_err.contains("内置"), "{empty_err}");
    assert!(shadow_builtin.is_dir());

    // 与 remove_from 一致：forget_known_enabled 失败时不得误删目标目录。
    #[cfg(unix)]
    {
        let guard_dir = write_valid_mod(&mods_dir, "guard-mod", "守护", "1.0.0");
        let outside_known = root.join("outside-known.json");
        fs::write(&outside_known, r#"{"known":["guard-mod"]}"#).unwrap();
        let _ = fs::remove_file(&known_path);
        std::os::unix::fs::symlink(&outside_known, &known_path).unwrap();
        let fail_err = uninstall(&mods_dir, "guard-mod", &bundled).unwrap_err();
        assert!(fail_err.contains("清理已知启用记录失败"), "{fail_err}");
        assert!(
            guard_dir.join("mod.toml").is_file(),
            "已知记录清理失败时不得删除目录"
        );
    }

    let _ = fs::remove_dir_all(&root);
}

mod import_and_usage;
