//! 宿主的工具与信号钩子的测试：名字与参数的规矩、停用后的报错、信号钩子收到的字段。

use std::rc::Rc;

use serde_json::json;

use super::*;
use crate::testkit::fixture;
use crate::{Intent, ModError};

#[test]
fn a_signal_hook_gets_the_name_and_its_fields() {
    let fx = fixture();
    fx.add(
        "greeter",
        "permissions = [\"speak\"]\n",
        r#"
        voocat.on("signal", function(sig)
            if sig.name == "returned" and sig.detail.minutes >= 60 then
                voocat.say("你走了 " .. sig.detail.minutes .. " 分钟")
            elseif sig.name == "session" then
                voocat.say("会话 " .. sig.detail.event)
            end
        end)
        "#,
    );
    let mut host = fx.host();
    let intents = host.on_signal("returned", json!({"minutes": 95}));
    assert_eq!(
        intents,
        vec![Intent::Say {
            text: "你走了 95 分钟".into()
        }]
    );
    assert!(host.on_signal("returned", json!({"minutes": 5})).is_empty());
    assert_eq!(
        host.on_signal("session", json!({"event": "lock"})),
        vec![Intent::Say {
            text: "会话 lock".into()
        }]
    );
    // 钩子出错只作废这一次，别的钩子照跑。
    fx.add(
        "clumsy",
        "permissions = [\"speak\"]\n",
        r#"
        voocat.on("signal", function(sig) error("手滑") end)
        voocat.on("signal", function(sig) voocat.say("还行") end)
        "#,
    );
    let mut host = fx.host();
    let intents = host.on_signal("booted", json!({}));
    assert_eq!(
        intents,
        vec![Intent::Say {
            text: "还行".into()
        }]
    );
    // 出过的错交得出去，带是哪个 mod、哪个钩子。取走就不再有。
    let failures = host.take_failures();
    assert_eq!(failures.len(), 1, "{failures:?}");
    assert!(
        matches!(&failures[0], ModError::Runtime { mod_id, message }
            if mod_id == "clumsy" && message.contains("钩子 signal") && message.contains("手滑")),
        "{failures:?}"
    );
    assert!(host.take_failures().is_empty());
    // 工具调用的错直接交给调用方，不进这里。
    assert!(host.call_tool("greeter__nope", json!({})).is_err());
    assert!(host.take_failures().is_empty());
}
#[test]
fn a_tool_called_without_arguments_gets_an_empty_table() {
    let fx = fixture();
    fx.add(
        "taker",
        "permissions = [\"speak\"]\n",
        r#"
        voocat.tool {
            name = "shout",
            description = "喊一声",
            run = function(args)
                voocat.say("拿到 " .. tostring(args.who))
            end,
        }
        "#,
    );
    let mut host = fx.host();
    // 模型省掉 arguments 是常事，args 不该是 nil。
    for args in [json!(null), json!({})] {
        let intents = host.call_tool("taker__shout", args).unwrap();
        assert_eq!(
            intents,
            vec![Intent::Say {
                text: "拿到 nil".into()
            }]
        );
    }
    assert_eq!(host.active_count(), 1);
}
#[test]
fn a_tool_name_too_long_for_the_api_is_refused_when_loading() {
    let fx = fixture();
    let too_long = format!("t{}", "a".repeat(29));
    fx.add(
        "long",
        "",
        &format!(
            "voocat.tool {{ name = \"{too_long}\", description = \"太长\", run = function() end }}"
        ),
    );
    let (_, reports) = ModHost::load(
        &fx.root,
        Rc::new(HostFns {
            state: Rc::new(|| json!({})),
            now_ms: Rc::new(|| 0),
        }),
    );
    assert!(!reports[0].ok);
    assert!(
        reports[0].message.contains("最多 29"),
        "{}",
        reports[0].message
    );
    // 带点或大写的名字也进不了工具表。
    fx.add(
        "dotted",
        "",
        "voocat.tool { name = \"a.b\", description = \"x\", run = function() end }",
    );
    let (_, reports) = ModHost::load(
        &fx.root,
        Rc::new(HostFns {
            state: Rc::new(|| json!({})),
            now_ms: Rc::new(|| 0),
        }),
    );
    let dotted = reports.iter().find(|r| r.id == "dotted").unwrap();
    assert!(!dotted.ok);
}
#[test]
fn the_host_knows_which_mods_it_owns_even_when_disabled() {
    let fx = fixture();
    fx.add(
        "sleeper",
        "",
        "voocat.tool { name = \"ping\", description = \"x\", run = function() end }",
    );
    fx.add(
        "ghost",
        "",
        "voocat.tool { name = \"ping\", description = \"x\", run = function() error(\"炸\") end }",
    );
    let mut host = fx.host();
    assert!(host.owns("sleeper") && host.owns("ghost"));
    assert!(!host.owns("nobody"));
    for _ in 0..5 {
        assert!(host.call_tool("ghost__ping", json!({})).is_err());
    }
    // 工具回调出错五次也算到停用，只是错交给调用方，不从 take_failures 走。
    assert!(host.take_failures().is_empty());
    // 停用的 mod 还在宿主里，只是工具从清单里走了。
    assert!(host.owns("ghost"));
    assert!(host.tools().iter().all(|tool| tool.mod_id != "ghost"));
    assert!(matches!(
        host.call_tool("ghost__ping", json!({})),
        Err(ModError::Disabled { mod_id, .. }) if mod_id == "ghost"
    ));
}
