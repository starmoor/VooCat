//! 官方 cozy-lines-v2 示例包的清单校验、叠载与全量共存回归测试。

use super::make_host;
use crate::testkit::fixture;

#[test]
fn official_cozy_lines_v2_example_loads_merges_and_coexists() {
    let repo_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("repo root");
    let examples_dir = repo_root.join("examples").join("mods");
    let cozy_dir = examples_dir.join("cozy-lines-v2");

    // 1. 清单字段精确校验。
    let manifest = crate::manifest::load(&cozy_dir).expect("cozy-lines-v2 清单应解析成功");
    assert_eq!(manifest.id, "cozy-lines-v2");
    assert_eq!(manifest.api_version, 2);
    assert_eq!(manifest.priority, 10);
    assert_eq!(manifest.load_after, vec!["default-lines"]);
    assert_eq!(manifest.capabilities, vec!["pools"]);

    // 2. 与模拟 default-lines 叠载：验证 MergedPools 叠加、命中新示例台词与防连续重复。
    let fx = fixture();
    let default_dir = fx.root.join("default-lines");
    std::fs::create_dir_all(&default_dir).unwrap();
    std::fs::write(
        default_dir.join("mod.toml"),
        "id = \"default-lines\"\nname = \"默认台词\"\nversion = \"0.1.0\"\napi_version = 2\ncapabilities = [\"pools\"]\n",
    )
    .unwrap();
    std::fs::write(
        default_dir.join("pools.toml"),
        "[petted]\nlines = [\"默认呼噜\"]\n[morning]\nlines = [\"默认早安\"]\n",
    )
    .unwrap();

    let copied_cozy = fx.root.join("cozy-lines-v2");
    std::fs::create_dir_all(&copied_cozy).unwrap();
    std::fs::copy(cozy_dir.join("mod.toml"), copied_cozy.join("mod.toml")).unwrap();
    std::fs::copy(cozy_dir.join("pools.toml"), copied_cozy.join("pools.toml")).unwrap();

    let (mut stacked, stack_reports) = make_host(&fx.root);
    assert!(
        stack_reports.iter().all(|r| r.ok),
        "叠载不应有失败：{stack_reports:?}"
    );
    let petted_entries = stacked.pools().entries("petted").to_vec();
    assert!(petted_entries.iter().any(|e| e.mod_id == "default-lines"));
    assert!(petted_entries.iter().any(|e| e.mod_id == "cozy-lines-v2"));
    assert!(petted_entries.len() >= 4);

    let mut hit_cozy = false;
    let mut prev = String::new();
    for seed in 0..24u64 {
        let picked = stacked.sample_pooled_speech("petted", seed).unwrap();
        assert_ne!(picked, prev, "第 {seed} 次抽样不应连续重复");
        if petted_entries
            .iter()
            .any(|e| e.mod_id == "cozy-lines-v2" && e.text == picked)
        {
            hit_cozy = true;
        }
        prev = picked;
    }
    assert!(hit_cozy, "确定性抽样应命中 cozy-lines-v2 新增台词");

    // 3. 全量加载仓库 examples/mods/*：零失败、零冲突。
    let (all_host, all_reports) = make_host(&examples_dir);
    assert!(
        all_reports.iter().all(|r| r.ok),
        "官方示例全量加载不应失败：{all_reports:?}"
    );
    assert!(all_host.active_count() >= 6);
    let summary = all_host.summary();
    let ids: Vec<&str> = summary["mods"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|m| m["id"].as_str())
        .collect();
    assert!(ids.contains(&"cozy-lines-v2"), "{ids:?}");
}
