//! 宿主的扩展校验与边界测试：提醒参数校验、人设收集、单 mod 自检与极大值定时器。

use super::super::super::*;
use crate::testkit::fixture;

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
