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

#[test]
fn lua_kv_persists_isolates_and_enforces_limits() {
    let fx = fixture();
    fx.add(
        "kv-a",
        "permissions = [\"speak\"]\n",
        r##"
        voocat.tool {
            name = "write",
            description = "写 KV",
            run = function(args)
                voocat.kv.set(args.k, args.v)
                local got = voocat.kv.get(args.k)
                local keys = voocat.kv.keys()
                voocat.say(got .. "#" .. tostring(#keys))
            end
        }
        voocat.tool {
            name = "read",
            description = "读 KV",
            run = function(args)
                local got = voocat.kv.get(args.k)
                voocat.say(got or "nil")
            end
        }
        voocat.tool {
            name = "del",
            description = "删 KV",
            run = function(args)
                local removed = voocat.kv.delete(args.k)
                voocat.say(tostring(removed))
            end
        }
        "##,
    );
    fx.add(
        "kv-b",
        "permissions = [\"speak\"]\n",
        r#"
        voocat.tool {
            name = "read",
            description = "读 KV",
            run = function(args)
                local got = voocat.kv.get(args.k)
                voocat.say(got or "empty")
            end
        }
        "#,
    );

    let (mut host, reports) = make_host(&fx.root);
    assert!(reports.iter().all(|r| r.ok), "{reports:?}");

    let intents = host
        .call_tool("kv-a__write", json!({"k": "mood.last", "v": "happy"}))
        .unwrap();
    assert_eq!(
        intents,
        vec![Intent::Say {
            text: "happy#1".into()
        }]
    );

    // kv-b 读不到 kv-a 的私有键。
    let other = host
        .call_tool("kv-b__read", json!({"k": "mood.last"}))
        .unwrap();
    assert_eq!(
        other,
        vec![Intent::Say {
            text: "empty".into()
        }]
    );

    // 非法 key 拦截并报清晰错误。
    let err = host
        .call_tool("kv-a__write", json!({"k": "../escape", "v": "x"}))
        .unwrap_err()
        .to_string();
    assert!(err.contains("仅允许"), "{err}");

    // 重载宿主后 kv-a 仍能从 .kv/kv-a.json 回读。
    let (mut host2, _) = make_host(&fx.root);
    let persisted = host2
        .call_tool("kv-a__read", json!({"k": "mood.last"}))
        .unwrap();
    assert_eq!(
        persisted,
        vec![Intent::Say {
            text: "happy".into()
        }]
    );

    // 删除后返回 true 且再次读取为 nil。
    let del = host2
        .call_tool("kv-a__del", json!({"k": "mood.last"}))
        .unwrap();
    assert_eq!(
        del,
        vec![Intent::Say {
            text: "true".into()
        }]
    );
    let after = host2
        .call_tool("kv-a__read", json!({"k": "mood.last"}))
        .unwrap();
    assert_eq!(after, vec![Intent::Say { text: "nil".into() }]);
}

#[test]
fn lua_say_with_kind_and_micro_whitelist() {
    let fx = fixture();
    fx.add(
        "outlet",
        "permissions = [\"speak\", \"act\"]\n",
        r#"
        voocat.tool {
            name = "ack",
            description = "常驻提醒",
            run = function()
                voocat.say("喝口水吧", "ack")
                voocat.say("点我试试", "interactive")
                voocat.micro("ear-twitch")
            end
        }
        voocat.tool {
            name = "bad_micro",
            description = "非法微动作",
            run = function()
                voocat.micro("not_a_real_micro")
            end
        }
        "#,
    );

    let (mut host, reports) = make_host(&fx.root);
    assert!(reports.iter().all(|r| r.ok), "{reports:?}");

    let intents = host.call_tool("outlet__ack", json!({})).unwrap();
    assert_eq!(
        intents,
        vec![
            Intent::SayWithKind {
                text: "喝口水吧".into(),
                kind: crate::SpeechKindTag::Ack,
            },
            Intent::SayWithKind {
                text: "点我试试".into(),
                kind: crate::SpeechKindTag::Interactive,
            },
            Intent::Micro {
                id: "ear_twitch".into(),
            },
        ]
    );

    let err = host
        .call_tool("outlet__bad_micro", json!({}))
        .unwrap_err()
        .to_string();
    assert!(err.contains("不认识微动作"), "{err}");
}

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
