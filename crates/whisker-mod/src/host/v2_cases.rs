//! Mod v2 编排与声明式台词池的宿主集成测试。

use std::rc::Rc;

use serde_json::json;

use super::*;
use crate::testkit::fixture;

fn make_host(root: &std::path::Path) -> (ModHost, Vec<ModReport>) {
    ModHost::load(
        root,
        Rc::new(HostFns {
            state: Rc::new(|| json!({})),
            now_ms: Rc::new(|| 1_000),
        }),
    )
}

#[test]
fn host_loads_by_priority_and_isolates_conflicts() {
    let fx = fixture();
    fx.add(
        "alpha",
        "api_version = 2\npriority = 10\npermissions = [\"speak\"]\n",
        r#"voocat.on("speech", function() return "来自 alpha" end)"#,
    );
    fx.add(
        "zeta",
        "api_version = 2\npriority = 50\npermissions = [\"speak\"]\n",
        r#"voocat.on("speech", function() return "来自 zeta" end)"#,
    );
    fx.add(
        "rival",
        "api_version = 2\npriority = 5\nconflicts = [\"zeta\"]\n",
        "",
    );

    let (mut host, reports) = make_host(&fx.root);
    assert_eq!(host.active_count(), 2);
    let loaded_ids: Vec<String> = host.summary()["mods"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["id"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(loaded_ids, vec!["zeta", "alpha"]);
    assert_eq!(
        host.on_speech("petted", "", json!({})).text.as_deref(),
        Some("来自 zeta")
    );
    let skipped = reports.iter().find(|r| r.id == "rival").unwrap();
    assert!(!skipped.ok);
    assert!(skipped.message.contains("冲突"));
}

#[test]
fn zero_lua_declarative_pools_merge_and_sample_via_host() {
    let fx = fixture();
    let base_dir = fx.root.join("base-pack");
    std::fs::create_dir_all(&base_dir).unwrap();
    std::fs::write(
        base_dir.join("mod.toml"),
        "id = \"base-pack\"\nname = \"基础词库\"\nversion = \"0.1.0\"\napi_version = 2\ncapabilities = [\"pools\"]\n",
    )
    .unwrap();
    std::fs::write(
        base_dir.join("pools.toml"),
        "[petted]\nlines = [\"呼噜一\", \"呼噜二\"]\n[morning]\nlines = [\"旧早安\"]\n",
    )
    .unwrap();

    let addon_dir = fx.root.join("addon-pack");
    std::fs::create_dir_all(&addon_dir).unwrap();
    std::fs::write(
        addon_dir.join("mod.toml"),
        "id = \"addon-pack\"\nname = \"扩展词库\"\nversion = \"0.1.0\"\napi_version = 2\nload_after = [\"base-pack\"]\ncapabilities = [\"pools\"]\n",
    )
    .unwrap();
    std::fs::write(
        addon_dir.join("pools.toml"),
        "[petted]\nmode = \"append\"\nlines = [\"呼噜三\"]\n[morning]\nmode = \"replace\"\nlines = [\"新早安\"]\n",
    )
    .unwrap();

    let (mut host, reports) = make_host(&fx.root);
    assert!(reports.iter().all(|r| r.ok), "{reports:?}");
    assert_eq!(host.active_count(), 2);
    assert_eq!(host.pools().entries("petted").len(), 3);
    assert_eq!(host.pools().entries("morning").len(), 1);
    assert_eq!(
        host.on_speech("morning", "", json!({})).text.as_deref(),
        Some("新早安")
    );

    // 连续通过 on_speech 抽样 petted 不会连续重复。
    let a = host.on_speech("petted", "", json!({})).text.unwrap();
    let b = host.on_speech("petted", "", json!({})).text.unwrap();
    assert_ne!(a, b);

    // 确定性种子抽样接口可直接工作。
    assert!(host.sample_pooled_speech("petted", 42).is_some());
    assert!(host.sample_pooled_speech("nonexistent", 42).is_none());
}
