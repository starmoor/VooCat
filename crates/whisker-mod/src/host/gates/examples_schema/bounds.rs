//! `docs/mod.schema.json` 枚举值、版本号、优先级与预算边界对齐回归测试。

use std::collections::BTreeSet;

use serde_json::Value;

use crate::manifest::{
    Budget, MAX_PRIORITY, MIN_PRIORITY, Manifest, Permission, VALID_CAPABILITIES,
};

use super::{all_permissions, load_schema, schema_i64, schema_str_enum, schema_u64};

#[test]
fn mod_schema_matches_manifest_enums_and_bounds() {
    let schema = load_schema();

    // permissions 枚举与 `manifest::Permission` 双向对齐。
    let schema_perms = schema_str_enum(&schema, "/properties/permissions/items/enum");
    let rust_perms: BTreeSet<String> = all_permissions()
        .iter()
        .map(|p| {
            serde_json::to_value(p)
                .unwrap()
                .as_str()
                .unwrap()
                .to_string()
        })
        .collect();
    assert_eq!(
        schema_perms, rust_perms,
        "schema permissions 与 Rust 枚举漂移"
    );
    for raw in &schema_perms {
        let parsed: Permission = serde_json::from_value(Value::String(raw.clone()))
            .unwrap_or_else(|e| panic!("schema 权限 {raw:?} 无法反序列化：{e}"));
        assert!(all_permissions().contains(&parsed));
    }

    // capabilities 白名单与 `VALID_CAPABILITIES` 对齐。
    let schema_caps = schema_str_enum(&schema, "/properties/capabilities/items/enum");
    let rust_caps: BTreeSet<String> = VALID_CAPABILITIES
        .iter()
        .map(|s| (*s).to_string())
        .collect();
    assert_eq!(schema_caps, rust_caps, "schema capabilities 与白名单漂移");

    // api_version 枚举与 `Manifest::parse` 实际校验一致。
    let mut api_versions: Vec<u64> = schema
        .pointer("/properties/api_version/enum")
        .and_then(Value::as_array)
        .unwrap()
        .iter()
        .map(|v| v.as_u64().unwrap())
        .collect();
    api_versions.sort_unstable();
    assert_eq!(api_versions, vec![1, 2]);
    for ver in &api_versions {
        let toml =
            format!("id = \"ok\"\nname = \"ok\"\nversion = \"0.1.0\"\napi_version = {ver}\n");
        assert!(Manifest::parse(&toml).is_ok(), "api_version={ver} 应通过");
    }
    for bad_ver in [0u64, 3] {
        let toml =
            format!("id = \"ok\"\nname = \"ok\"\nversion = \"0.1.0\"\napi_version = {bad_ver}\n");
        assert!(
            Manifest::parse(&toml).is_err(),
            "api_version={bad_ver} 应被拒"
        );
    }

    // priority 区间与 `MIN_PRIORITY..=MAX_PRIORITY` 及解析校验一致。
    let min_p = schema_i64(&schema, "/properties/priority/minimum");
    let max_p = schema_i64(&schema, "/properties/priority/maximum");
    assert_eq!(
        (min_p, max_p),
        (i64::from(MIN_PRIORITY), i64::from(MAX_PRIORITY))
    );
    assert_eq!((MIN_PRIORITY, MAX_PRIORITY), (-1000, 1000));
    for ok_p in [MIN_PRIORITY, 0, MAX_PRIORITY] {
        let toml = format!("id = \"ok\"\nname = \"ok\"\nversion = \"0.1.0\"\npriority = {ok_p}\n");
        assert!(Manifest::parse(&toml).is_ok(), "priority={ok_p} 应通过");
    }
    for bad_p in [MIN_PRIORITY - 1, MAX_PRIORITY + 1] {
        let toml = format!("id = \"ok\"\nname = \"ok\"\nversion = \"0.1.0\"\npriority = {bad_p}\n");
        assert!(Manifest::parse(&toml).is_err(), "priority={bad_p} 应被拒");
    }

    // budget 默认值与夹紧上下界一致。
    let def = Budget::default();
    let low = Budget {
        instructions: 0,
        memory_mb: 0,
    }
    .clamped();
    let high = Budget {
        instructions: u64::MAX,
        memory_mb: u64::MAX,
    }
    .clamped();
    assert_eq!(
        schema_u64(
            &schema,
            "/properties/budget/properties/instructions/default"
        ),
        def.instructions
    );
    assert_eq!(
        schema_u64(
            &schema,
            "/properties/budget/properties/instructions/minimum"
        ),
        low.instructions
    );
    assert_eq!(
        schema_u64(
            &schema,
            "/properties/budget/properties/instructions/maximum"
        ),
        high.instructions
    );
    assert_eq!(
        schema_u64(&schema, "/properties/budget/properties/memory_mb/default"),
        def.memory_mb
    );
    assert_eq!(
        schema_u64(&schema, "/properties/budget/properties/memory_mb/minimum"),
        low.memory_mb
    );
    assert_eq!(
        schema_u64(&schema, "/properties/budget/properties/memory_mb/maximum"),
        high.memory_mb
    );
}
