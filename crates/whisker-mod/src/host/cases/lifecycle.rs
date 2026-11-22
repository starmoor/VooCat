//! 宿主的生命周期与扩展测试：加载报错、钩子改话、定时器、状态素材、热重载与校验。

use std::rc::Rc;

use super::super::*;
use crate::testkit::{Fixture, fixture};

#[test]
fn a_broken_init_keeps_the_mod_out_and_says_why() {
    let fx = fixture();
    fx.add(
        "broken",
        "",
        r#"
        voocat.tool {
            name = "oops",
        "#,
    );
    fx.add(
        "acts-in-init",
        "",
        r#"
        voocat.say("我现在就要说话")
        "#,
    );
    let wrong = Fixture::add(&fx, "wrong-dir", "", "");
    std::fs::write(
        wrong.join("mod.toml"),
        "id = \"other-id\"\nname = \"x\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    fx.add(
        "fine",
        "",
        r#"
        voocat.tool { name = "ok", description = "没事", run = function() end }
        "#,
    );
    let (host, reports) = ModHost::load(
        &fx.root,
        Rc::new(HostFns {
            state: Rc::new(|| json!({})),
            now_ms: Rc::new(|| 0),
        }),
    );
    let by_id = |id: &str| reports.iter().find(|r| r.id == id).unwrap();
    assert!(
        by_id("broken").message.contains("跑不起来"),
        "{}",
        by_id("broken").message
    );
    assert!(
        by_id("acts-in-init").message.contains("只能登记"),
        "{}",
        by_id("acts-in-init").message
    );
    assert!(by_id("wrong-dir").message.contains("不一致"));
    assert!(by_id("fine").ok);
    assert_eq!(host.tools().len(), 1);
}

#[test]
fn a_speech_hook_can_rewrite_the_line_or_add_an_action() {
    let fx = fixture();
    fx.add(
        "rephraser",
        "permissions = [\"speak\", \"act\"]\n",
        r#"
        voocat.on("speech", function(info)
            if info.reason == "water" then
                voocat.act("stretch")
                return "去倒杯水吧，我也顺便伸个懒腰。"
            end
        end)
        "#,
    );
    fx.add(
        "second",
        "permissions = [\"speak\"]\n",
        r#"
        voocat.on("speech", function(info)
            return "第二个钩子的话不该赢"
        end)
        "#,
    );
    // 换掉猫说的话等于替它说话，要 speak 权限。没声明的钩子按越权作废。
    fx.add(
        "third-muted",
        "permissions = [\"act\"]\n",
        r#"
        voocat.on("speech", function(info)
            voocat.act("stretch")
            return "没有 speak 还硬要改话"
        end)
        "#,
    );
    let mut host = fx.host();
    let outcome = host.on_speech("water", "该喝水啦", json!({}));
    assert_eq!(
        outcome.text.as_deref(),
        Some("去倒杯水吧，我也顺便伸个懒腰。")
    );
    // 越权的那个钩子整个作废，它顺手交出的动作也不做。
    assert_eq!(outcome.intents.len(), 1, "{:?}", outcome.intents);
    let failures = host
        .take_failures()
        .iter()
        .map(|error| error.to_string())
        .collect::<Vec<_>>();
    assert!(
        failures
            .iter()
            .any(|error| error.contains("third-muted") && error.contains("speak")),
        "{failures:?}"
    );
    let outcome = host.on_speech("returned", "回来啦", json!({}));
    assert_eq!(outcome.text.as_deref(), Some("第二个钩子的话不该赢"));
}

#[test]
fn timers_fire_once_per_period() {
    let fx = fixture();
    fx.add(
        "ticker",
        "permissions = [\"speak\"]\n",
        r#"
        voocat.every(1, function()
            voocat.say("整点喵一声")
        end)
        "#,
    );
    let mut host = fx.host();
    let now = fx.now.get();
    assert!(host.timers_due(now).is_empty());
    assert!(host.timers_due(now + 59_999).is_empty());
    let fired = host.timers_due(now + 60_000);
    assert_eq!(fired.len(), 1);
    assert_eq!(fired[0].0, "ticker");
    assert_eq!(fired[0].1.len(), 1);
    assert!(host.timers_due(now + 60_001).is_empty());
    assert_eq!(host.timers_due(now + 120_000).len(), 1);
}

#[test]
fn state_and_assets_go_through_the_host_and_need_permission() {
    let fx = fixture();
    let dir = fx.add(
        "reader",
        "permissions = [\"state\", \"assets\"]\n",
        r#"
        voocat.tool {
            name = "look",
            description = "看一眼现状",
            run = function()
                local s = voocat.state()
                local bytes = voocat.read("icon.png")
                return s.presence .. ":" .. #bytes
            end,
        }
        voocat.tool {
            name = "outside",
            description = "读目录外的文件",
            run = function()
                return voocat.read("../../secrets.txt")
            end,
        }
        "#,
    );
    std::fs::write(dir.join("icon.png"), [1u8, 2, 3]).unwrap();
    let mut host = fx.host();
    assert!(host.call_tool("reader__look", json!({})).is_ok());
    // 带路径的名字在拼路径之前就被拦下，mod 目录外的东西读不到。
    let err = host
        .call_tool("reader__outside", json!({}))
        .unwrap_err()
        .to_string();
    assert!(err.contains("不能带路径"), "{err}");
}

#[test]
fn reload_picks_up_changes() {
    let fx = fixture();
    let dir = fx.add(
        "changing",
        "",
        r#"
        voocat.tool { name = "one", description = "一", run = function() end }
        "#,
    );
    let mut host = fx.host();
    assert_eq!(host.tools().len(), 1);
    std::fs::write(
        dir.join("init.lua"),
        r#"
        voocat.tool { name = "one", description = "一", run = function() end }
        voocat.tool { name = "two", description = "二", run = function() end }
        "#,
    )
    .unwrap();
    let reports = host.reload();
    assert!(reports.iter().all(|r| r.ok));
    assert_eq!(host.tools().len(), 2);
}

#[test]
fn reminders_from_a_mod_are_validated() {
    let fx = fixture();
    fx.add(
        "nudger",
        "permissions = [\"reminders\"]\n",
        r#"
        voocat.tool {
            name = "nudge",
            description = "加提醒",
            run = function(args)
                voocat.set_reminder {
                    text = args.text,
                    every_minutes = args.every,
                    from = args.from,
                    to = args.to,
                }
            end,
        }
        "#,
    );
    let mut host = fx.host();
    let intents = host
        .call_tool(
            "nudger__nudge",
            json!({"text": "看看远处", "every": 45, "from": "9:00", "to": "18:00"}),
        )
        .unwrap();
    assert_eq!(
        intents,
        vec![Intent::SetReminder {
            text: "看看远处".into(),
            every_minutes: 45,
            from: Some(9 * 3600),
            to: Some(18 * 3600),
        }]
    );
    for (args, needle) in [
        (json!({"text": "x", "every": 2}), "every_minutes"),
        (json!({"text": "x", "every": 30, "from": "9:00"}), "一起给"),
        (
            json!({"text": "x", "every": 30, "from": "nine", "to": "10:00"}),
            "这样的时间",
        ),
        (json!({"every": 30}), "text"),
    ] {
        let err = host
            .call_tool("nudger__nudge", args)
            .unwrap_err()
            .to_string();
        assert!(err.contains(needle), "{needle}: {err}");
    }
}

#[test]
fn persona_extras_are_collected_in_load_order() {
    let fx = fixture();
    fx.add("aaa", "", r#"voocat.persona { traits = "话多" }"#);
    fx.add("bbb", "", r#"voocat.persona { style = "爱用感叹号" }"#);
    let host = fx.host();
    let extras = host.persona_extras();
    assert_eq!(extras.len(), 2);
    assert_eq!(extras[0].traits, "话多");
    assert_eq!(extras[1].style, "爱用感叹号");
}

#[test]
fn check_describes_one_mod_or_says_why_it_does_not_load() {
    let fx = fixture();
    let dir = fx.add(
        "polite",
        "permissions = [\"speak\"]\n",
        r#"
        voocat.on("speech", function() end)
        voocat.every(15, function() voocat.say("hi") end)
        voocat.tool { name = "thank", description = "道谢", run = function() end }
        "#,
    );
    let found = ModHost::check(&dir).unwrap();
    assert_eq!(found["id"], "polite");
    assert_eq!(found["tools"][0]["name"], "polite__thank");
    assert_eq!(found["hooks"]["speech"], 1);
    assert_eq!(found["timers"], json!([15]));
    assert_eq!(found["permissions"], json!(["speak"]));
    let broken = fx.add("broken", "", "voocat.nope()");
    let err = ModHost::check(&broken).unwrap_err();
    assert!(err.contains("跑不起来"), "{err}");
}

#[test]
fn timers_due_at_u64_max_fires_once_without_looping() {
    let fx = fixture();
    fx.add(
        "tick",
        r#"permissions = ["speak"]"#,
        r#"voocat.every(1, function() voocat.say("叮") end)"#,
    );
    let mut host = fx.host();
    let fired = host.timers_due(u64::MAX);
    assert_eq!(fired.len(), 1, "单次调用每个到点定时器只应触发一次");
    assert_eq!(fired[0].0, "tick");
}
