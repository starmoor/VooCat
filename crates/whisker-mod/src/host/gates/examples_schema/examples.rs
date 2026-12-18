//! 官方示例 mod 全量加载、`ModHost::check` 契约与文档覆盖回归测试。

use std::{collections::BTreeSet, fs};

use serde_json::Value;

use crate::{host::ModHost, manifest};

use super::{EXPECTED_EXAMPLES, load_schema, repo_path, schema_i64, schema_str_enum, schema_u64};

#[test]
fn all_official_example_mods_load_check_and_match_schema() {
    let schema = load_schema();
    let schema_perms = schema_str_enum(&schema, "/properties/permissions/items/enum");
    let schema_caps = schema_str_enum(&schema, "/properties/capabilities/items/enum");
    let api_versions: BTreeSet<u64> = schema
        .pointer("/properties/api_version/enum")
        .and_then(Value::as_array)
        .unwrap()
        .iter()
        .map(|v| v.as_u64().unwrap())
        .collect();
    let min_p = schema_i64(&schema, "/properties/priority/minimum");
    let max_p = schema_i64(&schema, "/properties/priority/maximum");
    let min_inst = schema_u64(
        &schema,
        "/properties/budget/properties/instructions/minimum",
    );
    let max_inst = schema_u64(
        &schema,
        "/properties/budget/properties/instructions/maximum",
    );
    let min_mem = schema_u64(&schema, "/properties/budget/properties/memory_mb/minimum");
    let max_mem = schema_u64(&schema, "/properties/budget/properties/memory_mb/maximum");

    let root = repo_path("examples/mods");
    let mut dirs: Vec<String> = fs::read_dir(&root)
        .unwrap()
        .map(|e| e.unwrap())
        .filter_map(|e| {
            let name = e.file_name().to_str()?.to_string();
            if name.starts_with('.') || name == "__MACOSX" {
                return None;
            }
            e.file_type().ok()?.is_dir().then_some(name)
        })
        .collect();
    dirs.sort();
    assert!(
        dirs.len() >= EXPECTED_EXAMPLES.len(),
        "官方示例 mod 数量不足：{dirs:?}"
    );
    for expected in EXPECTED_EXAMPLES {
        assert!(
            dirs.iter().any(|d| d == expected),
            "缺少官方示例 mod {expected}，实际：{dirs:?}"
        );
    }

    for id in &dirs {
        let dir = root.join(id);
        let m = manifest::load(&dir).unwrap_or_else(|e| panic!("示例 mod {id} 清单加载失败：{e}"));
        assert_eq!(&m.id, id, "示例 mod 目录名与清单 id 不一致");
        assert!(
            api_versions.contains(&u64::from(m.api_version)),
            "示例 mod {id} api_version={} 不在 schema 枚举中",
            m.api_version
        );
        assert!(
            (min_p..=max_p).contains(&i64::from(m.priority)),
            "示例 mod {id} priority={} 超出 schema 区间",
            m.priority
        );
        for perm in &m.permissions {
            let key = serde_json::to_value(perm)
                .unwrap()
                .as_str()
                .unwrap()
                .to_string();
            assert!(
                schema_perms.contains(&key),
                "示例 mod {id} 权限 {key} 未在 schema 中声明"
            );
        }
        for cap in &m.capabilities {
            assert!(
                schema_caps.contains(cap),
                "示例 mod {id} 能力 {cap} 未在 schema 中声明"
            );
        }
        assert!(
            (min_inst..=max_inst).contains(&m.budget.instructions),
            "示例 mod {id} budget.instructions={} 超出 schema 区间",
            m.budget.instructions
        );
        assert!(
            (min_mem..=max_mem).contains(&m.budget.memory_mb),
            "示例 mod {id} budget.memory_mb={} 超出 schema 区间",
            m.budget.memory_mb
        );

        if EXPECTED_EXAMPLES.contains(&id.as_str()) {
            if dir.join("sprites.toml").is_file() {
                assert!(
                    m.capabilities.iter().any(|c| c == "sprites"),
                    "示例 mod {id} 含 sprites.toml 但未在 capabilities 声明 \"sprites\""
                );
            }
            if dir.join("pools.toml").is_file() {
                assert!(
                    m.capabilities.iter().any(|c| c == "pools"),
                    "示例 mod {id} 含 pools.toml 但未在 capabilities 声明 \"pools\""
                );
            }
        }

        let info = ModHost::check(&dir)
            .unwrap_or_else(|e| panic!("示例 mod {id} ModHost::check 失败：{e}"));
        const REQUIRED_CHECK_KEYS: &[&str] = &[
            "id",
            "name",
            "version",
            "api_version",
            "capabilities",
            "pools",
            "sprites",
            "tools",
            "hooks",
            "timers",
        ];
        let obj = info
            .as_object()
            .unwrap_or_else(|| panic!("示例 mod {id} ModHost::check 应返回 JSON 对象：{info}"));
        for key in REQUIRED_CHECK_KEYS {
            assert!(
                obj.contains_key(*key),
                "示例 mod {id} ModHost::check 缺少顶层键 {key:?}：{info}"
            );
        }
        assert_eq!(info["id"], Value::String(id.clone()));
        let sprites = info["sprites"]
            .as_array()
            .unwrap_or_else(|| panic!("示例 mod {id} 缺少 sprites 数组：{info}"));
        if id == "pixel-cat-v2" {
            let idle = sprites
                .iter()
                .find(|item| item["key"] == "idle")
                .unwrap_or_else(|| panic!("pixel-cat-v2 的 sprites 缺少 idle：{sprites:?}"));
            assert_eq!(idle["file"], "assets/idle.png");
            assert_eq!(idle["frames"], 2);
            assert_eq!(idle["fps"], 4);
            assert_eq!(idle["anchor_x"], 0);
            assert_eq!(idle["anchor_y"], 0);
        } else if id == "cozy-lines-v2" {
            assert!(
                sprites.is_empty(),
                "cozy-lines-v2 不应含 sprites：{sprites:?}"
            );
            assert!(
                info["pools"].as_u64().unwrap_or(0) > 0,
                "cozy-lines-v2 的 pools 应大于 0：{info}"
            );
        }
    }

    let mods_doc_path = repo_path("docs/MODS.md");
    let mods_doc = fs::read_to_string(&mods_doc_path)
        .unwrap_or_else(|e| panic!("读取 {} 失败：{e}", mods_doc_path.display()));
    for expected in EXPECTED_EXAMPLES {
        let token = format!("`{expected}`");
        assert!(
            mods_doc.contains(&token),
            "docs/MODS.md 缺少官方示例 {token} 的说明"
        );
    }
}
