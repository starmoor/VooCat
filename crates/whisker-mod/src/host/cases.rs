//! 宿主的测试：装 mod、调工具、预算拦截与危险库隔离。

mod lifecycle;
mod security;

use super::*;
use crate::sandbox::BUDGET_MESSAGE;
use crate::testkit::fixture;

#[test]
fn a_registered_tool_can_be_called_and_hands_back_intents() {
    let fx = fixture();
    fx.add(
        "greeter",
        "permissions = [\"speak\"]\n",
        r#"
        voocat.tool {
            name = "greet",
            description = "跟主人打个招呼",
            parameters = { type = "object", properties = { tone = { type = "string" } } },
            run = function(args)
                voocat.say("喵～" .. tostring(args.tone))
            end,
        }
        "#,
    );
    let mut host = fx.host();
    let tools = host.tools();
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0].full_name(), "greeter__greet");
    assert_eq!(
        tools[0].spec.parameters["properties"]["tone"]["type"],
        "string"
    );
    let intents = host
        .call_tool("greeter__greet", json!({"tone": "温柔"}))
        .unwrap();
    assert_eq!(
        intents,
        vec![Intent::Say {
            text: "喵～温柔".into()
        }]
    );
}

#[test]
fn a_tool_without_permission_names_the_missing_one() {
    let fx = fixture();
    fx.add(
        "quiet",
        "",
        r#"
        voocat.tool {
            name = "shout",
            description = "大声喊",
            run = function()
                voocat.say("喂！")
            end,
        }
        "#,
    );
    let mut host = fx.host();
    let err = host
        .call_tool("quiet__shout", json!({}))
        .unwrap_err()
        .to_string();
    assert!(err.contains("speak"), "{err}");
    // 没登记的工具与不存在的 mod 都说清楚。
    assert!(host.call_tool("quiet__nope", json!({})).is_err());
    assert!(host.call_tool("ghost__shout", json!({})).is_err());
    assert!(host.call_tool("noprefix", json!({})).is_err());
}

#[test]
fn an_infinite_loop_is_cut_off_and_the_host_keeps_working() {
    let fx = fixture();
    fx.add(
        "looper",
        "budget = { instructions = 200000 }\n",
        r#"
        voocat.tool {
            name = "spin",
            description = "转圈",
            run = function()
                while true do end
            end,
        }
        "#,
    );
    fx.add(
        "sane",
        "",
        r#"
        voocat.tool {
            name = "ping",
            description = "应一声",
            run = function()
                return "pong"
            end,
        }
        "#,
    );
    let mut host = fx.host();
    let started = std::time::Instant::now();
    let err = host
        .call_tool("looper__spin", json!({}))
        .unwrap_err()
        .to_string();
    assert!(err.contains(BUDGET_MESSAGE), "{err}");
    assert!(started.elapsed() < std::time::Duration::from_secs(2));
    assert!(host.call_tool("sane__ping", json!({})).is_ok());
    // 连续出错到上限就停用，之后工具也从清单里消失。
    for _ in 0..4 {
        let _ = host.call_tool("looper__spin", json!({}));
    }
    let summary = host.summary();
    assert!(
        summary["mods"][0]["disabled"].as_str().is_some(),
        "{summary}"
    );
    let names: Vec<String> = host.tools().iter().map(|t| t.full_name()).collect();
    assert_eq!(names, vec!["sane__ping".to_string()]);
}

#[test]
fn a_memory_hog_hits_the_limit() {
    let fx = fixture();
    fx.add(
        "hog",
        "budget = { memory_mb = 1 }\n",
        r#"
        voocat.tool {
            name = "grow",
            description = "吃内存",
            run = function()
                local parts = {}
                for i = 1, 100000 do parts[#parts + 1] = string.rep("x", 10000) end
                return #parts
            end,
        }
        "#,
    );
    let mut host = fx.host();
    let err = host
        .call_tool("hog__grow", json!({}))
        .unwrap_err()
        .to_string();
    assert!(err.contains("memory"), "{err}");
}

#[test]
fn the_dangerous_libraries_are_not_there() {
    // 工具的返回值不交出来，让 mod 把答案说出来再从意图里读。
    let fx = fixture();
    fx.add(
        "peeker",
        "permissions = [\"speak\"]\n",
        r#"
        voocat.tool {
            name = "peek",
            description = "看一眼有什么",
            run = function()
                local names = { "io", "os", "require", "dofile", "loadfile", "load", "package", "debug", "coroutine" }
                for i, name in ipairs(names) do
                    if _G[name] ~= nil then voocat.say(name .. " 还在：" .. type(_G[name])) end
                end
            end,
        }
        "#,
    );
    let mut host = fx.host();
    let intents = host.call_tool("peeker__peek", json!({})).unwrap();
    assert!(intents.is_empty(), "这些名字都该是 nil：{intents:?}");
}

#[test]
fn a_pathological_pattern_is_cut_off_but_plain_search_is_not() {
    let fx = fixture();
    fx.add(
        "matcher",
        "permissions = [\"speak\"]\n",
        r#"
        voocat.tool {
            name = "pattern",
            description = "走模式的匹配",
            run = function()
                return string.find(string.rep("a", 9000), "a*")
            end,
        }
        voocat.tool {
            name = "crazy",
            description = "病态模式",
            run = function()
                return string.find(string.rep("a", 8000), "(a+)(a+)b")
            end,
        }
        voocat.tool {
            name = "plain",
            description = "字面查找不受 8 KB 上限管",
            run = function()
                local at = string.find(string.rep("ab", 6000) .. "needle", "needle", 1, true)
                local key, value = string.match("k=v", "(%w)=(%w)")
                local swapped, count = string.gsub("a b", "%s", "_")
                voocat.say(string.format("%d %s %s %s %d", at, key, value, swapped, count))
            end,
        }
        "#,
    );
    let mut host = fx.host();
    let long = host
        .call_tool("matcher__pattern", json!({}))
        .unwrap_err()
        .to_string();
    assert!(
        long.contains("超过 8192 字节") && long.contains("字面查找不受限"),
        "{long}"
    );
    let crazy = host
        .call_tool("matcher__crazy", json!({}))
        .unwrap_err()
        .to_string();
    assert!(crazy.contains(crate::pattern::STEP_MESSAGE), "{crazy}");
    let found = host.call_tool("matcher__plain", json!({})).unwrap();
    assert_eq!(
        found,
        vec![Intent::Say {
            text: "12001 k v a_b 1".into()
        }]
    );
}
