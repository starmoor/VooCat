//! Mod v2 编排与声明式台词池的宿主集成测试。
//! 子模块导航：官方 cozy-lines-v2 示例叠载回归 example。

mod example;

use std::rc::Rc;

use serde_json::json;

use super::*;
use crate::testkit::fixture;

pub(super) fn make_host(root: &std::path::Path) -> (ModHost, Vec<ModReport>) {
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
