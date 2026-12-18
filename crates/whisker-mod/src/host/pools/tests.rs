//! 声明式台词/反馈池的叠加合并、权重抽样防重与边界校验单元测试。

use super::*;

#[test]
fn append_and_replace_merge_correctly() {
    let p1 = ModPools::parse(
        r#"
        [petted]
        lines = ["呼噜呼噜", { text = "挠耳根", weight = 5 }]
        [morning]
        lines = ["早安"]
        "#,
    )
    .unwrap();
    let p2 = ModPools::parse(
        r#"
        [petted]
        mode = "append"
        lines = ["再摸两下"]
        [morning]
        mode = "replace"
        lines = ["起床干活啦"]
        "#,
    )
    .unwrap();

    let mut merged = MergedPools::new();
    merged.merge_mod("base", &p1);
    merged.merge_mod("addon", &p2);

    let petted: Vec<&str> = merged
        .entries("petted")
        .iter()
        .map(|e| e.text.as_str())
        .collect();
    assert_eq!(petted, vec!["呼噜呼噜", "挠耳根", "再摸两下"]);

    let morning: Vec<&str> = merged
        .entries("morning")
        .iter()
        .map(|e| e.text.as_str())
        .collect();
    assert_eq!(morning, vec!["起床干活啦"]);
    assert_eq!(merged.entries("morning")[0].mod_id, "addon");
}

#[test]
fn weighted_sampling_and_no_consecutive_repeat() {
    let pools = ModPools::parse(
        r#"
        [idle]
        lines = [
            { text = "轻条目", weight = 1 },
            { text = "重条目", weight = 50 },
            { text = "中条目", weight = 10 },
        ]
        "#,
    )
    .unwrap();
    let mut merged = MergedPools::new();
    merged.merge_mod("test", &pools);

    let mut prev = String::new();
    let mut heavy_hits = 0usize;
    let mut light_hits = 0usize;
    for step in 0..120u64 {
        let picked = merged.sample("idle", step).unwrap().text.clone();
        assert_ne!(picked, prev, "第 {step} 次抽样不应连续重复");
        if picked == "重条目" {
            heavy_hits += 1;
        } else if picked == "轻条目" {
            light_hits += 1;
        }
        prev = picked;
    }
    assert!(heavy_hits > light_hits, "高权重应明显多于低权重");
}

#[test]
fn oversized_pools_file_and_invalid_weights_are_rejected() {
    assert!(
        ModPools::parse("[idle]\nlines = [{ text = \"坏权重\", weight = 0 }]")
            .unwrap_err()
            .contains("weight")
    );
    assert!(
        ModPools::parse("[idle]\nlines = [{ text = \"坏权重\", weight = 101 }]")
            .unwrap_err()
            .contains("weight")
    );

    let dir = std::env::temp_dir().join(format!("voocat-pools-big-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let big = format!(
        "[idle]\nlines = [\"{}\"]\n",
        "a".repeat(MAX_POOLS_BYTES as usize)
    );
    std::fs::write(dir.join("pools.toml"), big).unwrap();
    let err = ModPools::load_optional(&dir).unwrap_err();
    assert!(err.contains("pools.toml") && err.contains("超过"), "{err}");
    let _ = std::fs::remove_dir_all(&dir);
}
