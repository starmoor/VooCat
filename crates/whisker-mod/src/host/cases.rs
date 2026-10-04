//! 宿主的测试：装 mod、调工具、钩子改话、定时器、跑飞与越权被拦。

use std::rc::Rc;

use super::*;
use crate::sandbox::BUDGET_MESSAGE;
use crate::testkit::{Fixture, fixture};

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

#[cfg(unix)]
#[test]
fn links_as_the_entry_script_or_the_manifest_are_not_followed() {
    use std::os::unix::fs::symlink;
    // macOS 上解压 zip 会保留链接。清单与入口脚本是个链接的话，指到哪就把哪里的内容当 mod 装。
    // 素材早就不跟链接，这里补上同一条规矩。
    let fx = fixture();
    let outside = std::env::temp_dir().join(format!("voocat-mod-target-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&outside);
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(
        outside.join("mod.toml"),
        "id = \"linked\"\nname = \"linked\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    std::fs::write(
        outside.join("init.lua"),
        "voocat.tool { name = \"x\", description = \"x\", run = function() end }",
    )
    .unwrap();
    let dir = fx.root.join("linked");
    std::fs::create_dir_all(&dir).unwrap();
    symlink(outside.join("mod.toml"), dir.join("mod.toml")).unwrap();
    symlink(outside.join("init.lua"), dir.join("init.lua")).unwrap();
    let err = ModHost::check(&dir).unwrap_err();
    assert!(err.contains("链接") && err.contains("mod.toml"), "{err}");
    let (_, reports) = ModHost::load(&fx.root, crate::testkit::Fixture::plain_host_fns());
    let report = reports.iter().find(|r| r.id == "linked").unwrap();
    assert!(
        !report.ok && report.message.contains("链接"),
        "{}",
        report.message
    );
    // 清单换回普通文件，只剩入口脚本是链接。
    std::fs::remove_file(dir.join("mod.toml")).unwrap();
    std::fs::copy(outside.join("mod.toml"), dir.join("mod.toml")).unwrap();
    let err = ModHost::check(&dir).unwrap_err();
    assert!(err.contains("链接") && err.contains("init.lua"), "{err}");
    let _ = std::fs::remove_dir_all(&outside);
}

#[cfg(unix)]
#[test]
fn a_pipe_as_the_entry_script_is_refused_without_waiting_on_it() {
    // 命名管道当文件去读会一直等写的那一头。装 mod 的那一步从此不回来，主循环跟着停。
    let fx = fixture();
    let dir = fx.add("piped", "", "");
    std::fs::remove_file(dir.join("init.lua")).unwrap();
    // 没有 mkfifo 的机器上没法造管道，这条就不验了。
    let Ok(made) = std::process::Command::new("mkfifo")
        .arg(dir.join("init.lua"))
        .status()
    else {
        return;
    };
    assert!(made.success());
    let (tx, rx) = std::sync::mpsc::channel();
    let path = dir.clone();
    std::thread::spawn(move || {
        let _ = tx.send(ModHost::check(&path));
    });
    let checked = rx
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("装 mod 卡在管道上，没有回来");
    let err = checked.unwrap_err();
    assert!(err.contains("不是一个文件"), "{err}");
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
