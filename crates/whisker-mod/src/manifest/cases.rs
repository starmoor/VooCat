//! `mod.toml` 清单解析、预算夹紧、大小拒收与 v2 字段校验单元测试。

use super::*;

const FULL: &str = r#"
id = "night-owl"
name = "夜猫子"
version = "0.1.0"
description = "深夜提醒主人去睡"
permissions = ["speak", "reminders"]
"#;

#[test]
fn full_manifest_parses_with_defaults() {
    let m = Manifest::parse(FULL).unwrap();
    assert_eq!(m.id, "night-owl");
    assert_eq!(m.entry, "init.lua");
    assert_eq!(m.budget, Budget::default());
    assert!(m.allows(Permission::Speak));
    assert!(!m.allows(Permission::Act));
}

#[test]
fn bad_fields_are_errors_not_guesses() {
    let bad = |text: &str, needle: &str| {
        let err = Manifest::parse(text).err().unwrap().to_string();
        assert!(err.contains(needle), "{needle}: {err}");
    };
    bad(&FULL.replace("night-owl", "Night Owl"), "id 只能是");
    bad(&FULL.replace("0.1.0", "1.2"), "version");
    bad(
        &FULL.replace("[\"speak\", \"reminders\"]", "[\"speak\", \"speak\"]"),
        "重复",
    );
    bad(
        &FULL.replace(
            "permissions = [\"speak\", \"reminders\"]",
            "permission = []",
        ),
        "读不出来",
    );
    bad(
        &FULL.replace(
            "permissions = [\"speak\", \"reminders\"]",
            "entry = \"../x.lua\"",
        ),
        "entry",
    );
    bad(&FULL.replace("name = \"夜猫子\"", "name = \" \""), "name");
}

#[test]
fn an_oversized_manifest_is_refused_by_its_size() {
    let dir = std::env::temp_dir().join(format!("voocat-mod-manifest-big-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let text = format!(
        "{FULL}description = \"{}\"\n",
        "长".repeat(MAX_MANIFEST_BYTES as usize)
    );
    std::fs::write(dir.join("mod.toml"), text).unwrap();
    let err = load(&dir).unwrap_err().to_string();
    assert!(err.contains("mod.toml") && err.contains("超过"), "{err}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn budget_is_clamped() {
    let tiny: Budget = toml::from_str("instructions = 1\nmemory_mb = 0").unwrap();
    assert_eq!(
        tiny.clamped(),
        Budget {
            instructions: 10_000,
            memory_mb: 1
        }
    );
    let huge: Budget = toml::from_str("instructions = 999999999\nmemory_mb = 9999").unwrap();
    assert_eq!(
        huge.clamped(),
        Budget {
            instructions: 5_000_000,
            memory_mb: 32
        }
    );
}

#[test]
fn load_reports_a_missing_manifest() {
    let dir = std::env::temp_dir().join(format!("voocat-mod-manifest-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let err = load(&dir).unwrap_err().to_string();
    assert!(
        err.contains("mod.toml") && err.contains("不是 mod 目录"),
        "{err}"
    );
    std::fs::write(dir.join("mod.toml"), FULL).unwrap();
    assert_eq!(load(&dir).unwrap().id, "night-owl");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn v1_defaults_and_v2_fields_parse_cleanly() {
    let v1 = Manifest::parse(FULL).unwrap();
    assert_eq!(v1.api_version, 1);
    assert_eq!(v1.priority, 0);
    assert!(v1.load_after.is_empty());
    assert!(v1.conflicts.is_empty());
    assert!(v1.capabilities.is_empty());

    let v2_text = format!(
        "{FULL}api_version = 2\npriority = 50\nload_after = [\"base-pack\"]\nconflicts = [\"rival-pack\"]\ncapabilities = [\"speech\", \"pools\"]\n"
    );
    let v2 = Manifest::parse(&v2_text).unwrap();
    assert_eq!(v2.api_version, 2);
    assert_eq!(v2.priority, 50);
    assert_eq!(v2.load_after, vec!["base-pack"]);
    assert_eq!(v2.conflicts, vec!["rival-pack"]);
    assert_eq!(v2.capabilities, vec!["speech", "pools"]);
}

#[test]
fn v2_validation_rejects_bad_version_self_refs_and_unknown_caps() {
    let bad = |extra: &str, needle: &str| {
        let text = format!("{FULL}{extra}\n");
        let err = Manifest::parse(&text).err().unwrap().to_string();
        assert!(err.contains(needle), "{needle}: {err}");
    };
    bad("api_version = 3", "api_version");
    bad("api_version = 0", "api_version");
    bad("priority = 1001", "priority");
    bad("priority = -1001", "priority");
    bad("load_after = [\"night-owl\"]", "依赖自身");
    bad("load_after = [\"Bad_Id\"]", "不合规");
    bad("load_after = [\"alpha\", \"alpha\"]", "重复");
    bad("conflicts = [\"night-owl\"]", "与自身冲突");
    bad("conflicts = [\"alpha\", \"alpha\"]", "重复");
    bad("capabilities = [\"unknown\"]", "不支持");
    bad("capabilities = [\"speech\", \"speech\"]", "重复");
}
