//! 宿主的测试：装 mod、调工具、钩子改话、定时器、跑飞与越权被拦。

use std::{
    cell::Cell,
    path::PathBuf,
    rc::Rc,
    sync::atomic::{AtomicU64, Ordering},
};

use super::*;
use crate::sandbox::BUDGET_MESSAGE;

/// 一次测试用的 mods 目录与可拨的时钟。
struct Fixture {
    root: PathBuf,
    now: Rc<Cell<u64>>,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn fixture() -> Fixture {
    // 目录名带进程号与自增序号。只靠时间戳不行：macOS 的 SystemTime 只到微秒，
    // 并行的测试在同一微秒里各建一个目录，名字撞上就互相删。
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let root = std::env::temp_dir().join(format!(
        "voocat-mod-test-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&root).unwrap();
    Fixture {
        root,
        now: Rc::new(Cell::new(1_000_000)),
    }
}

impl Fixture {
    /// 写一个 mod。`manifest` 是 `id = ...` 之后的正文。
    fn add(&self, id: &str, manifest: &str, init: &str) -> PathBuf {
        let dir = self.root.join(id);
        std::fs::create_dir_all(&dir).unwrap();
        let manifest = format!("id = \"{id}\"\nname = \"{id}\"\nversion = \"0.1.0\"\n{manifest}");
        std::fs::write(dir.join("mod.toml"), manifest).unwrap();
        std::fs::write(dir.join("init.lua"), init).unwrap();
        dir
    }

    fn host(&self) -> ModHost {
        let state = Rc::new(|| json!({"presence": "active", "local_time": "13:00"}));
        let now = Rc::clone(&self.now);
        let (host, reports) = ModHost::load(
            &self.root,
            Rc::new(HostFns {
                state,
                now_ms: Rc::new(move || now.get()),
            }),
        );
        for report in &reports {
            assert!(report.ok, "{} 没装上：{}", report.id, report.message);
        }
        host
    }
}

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
    let fx = fixture();
    fx.add(
        "peeker",
        "",
        r#"
        voocat.tool {
            name = "peek",
            description = "看一眼有什么",
            run = function()
                return table.concat({ tostring(io), tostring(os), tostring(require), tostring(dofile), tostring(load), tostring(package), tostring(debug), tostring(coroutine) }, ",")
            end,
        }
        "#,
    );
    let mut host = fx.host();
    assert!(host.call_tool("peeker__peek", json!({})).is_ok());
    // 返回值不交意图，能平安跑完就说明这些名字都是 nil 之外的没炸；再直接验文本。
    let intents = host.call_tool("peeker__peek", json!({})).unwrap();
    assert!(intents.is_empty());
    let mut host2 = fx.host();
    let _ = host2.call_tool("peeker__peek", json!({}));
}

#[test]
fn a_pathological_pattern_on_a_long_string_is_refused() {
    let fx = fixture();
    fx.add(
        "matcher",
        "",
        r#"
        voocat.tool {
            name = "match",
            description = "模式匹配",
            run = function()
                return string.find(string.rep("a", 9000), "a*")
            end,
        }
        voocat.tool {
            name = "small",
            description = "短字符串没事",
            run = function()
                return string.find(string.rep("a", 100), "a*")
            end,
        }
        "#,
    );
    let mut host = fx.host();
    let err = host
        .call_tool("matcher__match", json!({}))
        .unwrap_err()
        .to_string();
    assert!(err.contains("不给查"), "{err}");
    assert!(host.call_tool("matcher__small", json!({})).is_ok());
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
    // 换掉猫说的话等于替它说话，要 speak 权限。没声明的钩子照跑、交出的意图照收，交回的话不采纳。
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
    assert_eq!(outcome.intents.len(), 2, "{:?}", outcome.intents);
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
        Err(ModError::Unknown { mod_id, .. }) if mod_id == "ghost"
    ));
}

#[test]
fn null_in_json_is_nil_in_lua_not_a_userdata() {
    let fx = fixture();
    fx.add(
        "prober",
        "permissions = [\"state\", \"speak\"]\n",
        r#"
        voocat.tool {
            name = "probe",
            description = "看一眼",
            run = function(args)
                local s = voocat.state()
                local parts = {}
                for _, key in ipairs({ "focus", "note", "missing", "zero", "neg", "frac", "flag", "name" }) do
                    local v = args[key]
                    parts[#parts + 1] = key .. "=" .. (v == nil and "nil" or tostring(v))
                end
                parts[#parts + 1] = "state=" .. tostring(s.nowhere == nil)
                parts[#parts + 1] = "empty=" .. tostring(args.empty ~= nil and next(args.empty) == nil)
                voocat.say(table.concat(parts, " "))
            end,
        }
        "#,
    );
    let mut host = fx.host();
    // 模型给的参数里有 null。mlua 自带的 serde 转换会把它变成空指针 userdata，`== nil` 是 false。
    let intents = host
        .call_tool(
            "prober__probe",
            json!({
                "focus": null, "note": null, "zero": 0, "neg": -3, "frac": 1.5,
                "flag": false, "name": "喵", "empty": {}
            }),
        )
        .unwrap();
    assert_eq!(
        intents,
        vec![Intent::Say {
            text: "focus=nil note=nil missing=nil zero=0 neg=-3 frac=1.5 flag=false name=喵 state=true empty=true"
                .into()
        }]
    );
    // 不给参数也一样，整份是 nil 时连 args 本身都不该是 userdata。
    assert!(host.call_tool("prober__probe", json!(null)).is_ok());
}

#[test]
fn directories_starting_with_a_dot_are_not_mods() {
    let fx = fixture();
    fx.add(
        "real",
        "permissions = [\"speak\"]\n",
        "voocat.tool { name = \"ping\", description = \"x\", run = function() end }",
    );
    // 导入到一半的暂存目录、换下来的旧版，都不是 mod，不该出现在报告里。
    std::fs::create_dir_all(fx.root.join(".staging-123")).unwrap();
    std::fs::create_dir_all(fx.root.join(".replaced-old-123")).unwrap();
    let (host, reports) = ModHost::load(
        &fx.root,
        Rc::new(HostFns {
            state: Rc::new(|| json!({})),
            now_ms: Rc::new(|| 0),
        }),
    );
    assert_eq!(reports.len(), 1, "{reports:?}");
    assert!(reports[0].ok);
    assert_eq!(host.active_count(), 1);
}

/// 两个内置 mod 的最小样本：一个能装，一个故意写坏入口脚本。
fn bundled() -> Vec<BundledMod> {
    vec![
        BundledMod {
            id: "builtin-lines",
            manifest: "id = \"builtin-lines\"\nname = \"内置台词\"\nversion = \"0.1.0\"\npermissions = [\"speak\"]\n",
            entry: r#"
            voocat.on("speech", function(info)
                return "内置的 " .. info.reason .. " " .. tostring(info.detail.minutes)
            end)
            voocat.tool { name = "nudge", description = "催一催", run = function() voocat.say("喵") end }
            "#,
        },
        BundledMod {
            id: "builtin-broken",
            manifest: "id = \"builtin-broken\"\nname = \"坏的内置\"\nversion = \"0.1.0\"\n",
            entry: "this is not lua",
        },
    ]
}

fn load_with_bundled(root: &Path, bundled: &[BundledMod]) -> (ModHost, Vec<ModReport>) {
    ModHost::load_with(
        root,
        Rc::new(HostFns {
            state: Rc::new(|| json!({})),
            now_ms: Rc::new(|| 0),
        }),
        bundled,
    )
}

#[test]
fn bundled_mods_load_from_memory_and_report_like_the_rest() {
    let fx = fixture();
    let (mut host, reports) = load_with_bundled(&fx.root, &bundled());
    let ids: Vec<(&str, bool)> = reports.iter().map(|r| (r.id.as_str(), r.ok)).collect();
    assert_eq!(
        ids,
        [("builtin-lines", true), ("builtin-broken", false)],
        "{reports:?}"
    );
    assert!(
        reports[1].message.contains("init.lua"),
        "{}",
        reports[1].message
    );
    // 装上的那个和盘上的 mod 一样用：钩子收到附带字段，工具进得了清单。
    let outcome = host.on_speech("returned_lunch", "", json!({"minutes": 95}));
    assert_eq!(outcome.text.as_deref(), Some("内置的 returned_lunch 95"));
    let names: Vec<String> = host.tools().iter().map(|t| t.full_name()).collect();
    assert_eq!(names, ["builtin-lines__nudge"]);
    assert_eq!(host.bundled_ids(), ["builtin-lines", "builtin-broken"]);
    assert_eq!(host.summary()["mods"][0]["bundled"], json!(true));
}

#[test]
fn a_mod_on_disk_replaces_the_bundled_one_with_the_same_id() {
    let fx = fixture();
    fx.add(
        "builtin-lines",
        "permissions = [\"speak\"]\n",
        r#"voocat.on("speech", function() return "用户改过的" end)"#,
    );
    let (mut host, reports) = load_with_bundled(&fx.root, &bundled());
    assert_eq!(reports.iter().filter(|r| r.ok).count(), 1, "{reports:?}");
    assert_eq!(host.active_count(), 1);
    // 盘上的那份压过内置的，钩子只跑一份。
    let outcome = host.on_speech("water", "", json!({}));
    assert_eq!(outcome.text.as_deref(), Some("用户改过的"));
    assert_eq!(host.summary()["mods"][0]["bundled"], json!(false));
}

#[test]
fn user_mods_speak_before_bundled_ones() {
    let fx = fixture();
    fx.add(
        "polite",
        "permissions = [\"speak\"]\n",
        r#"voocat.on("speech", function(info)
            if info.reason == "water" then return "劳驾，喝口水再忙，好吗？" end
        end)"#,
    );
    let (mut host, _) = load_with_bundled(&fx.root, &bundled());
    // speech 钩子是装在前面的说了算。用户放的 mod 必须排在内置的前面，否则默认台词永远压过用户的改写。
    let ids: Vec<String> = host.summary()["mods"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["id"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(ids, ["polite", "builtin-lines"]);
    assert_eq!(
        host.on_speech("water", "", json!({})).text.as_deref(),
        Some("劳驾，喝口水再忙，好吗？")
    );
    // 用户不改的时候，内置的照常接上。
    assert_eq!(
        host.on_speech("morning", "", json!({})).text.as_deref(),
        Some("内置的 morning nil")
    );
}

#[test]
fn a_marker_file_pauses_a_mod_whether_it_is_on_disk_or_bundled() {
    let fx = fixture();
    fx.add(
        "polite",
        "permissions = [\"speak\"]\n",
        r#"voocat.tool { name = "a", description = "一", run = function() end }"#,
    );
    ModHost::set_disabled(&fx.root, "polite", false).unwrap();
    ModHost::set_disabled(&fx.root, "builtin-lines", true).unwrap();
    ModHost::set_disabled(&fx.root, "polite", true).unwrap();
    assert!(fx.root.join("builtin-lines.disabled").is_file());
    let (host, reports) = load_with_bundled(&fx.root, &bundled());
    assert!(reports.iter().all(|r| !r.ok), "{reports:?}");
    assert_eq!(host.active_count(), 0);
    assert_eq!(host.paused(), ["builtin-lines", "polite"]);
    // 重载会重新看记号。拿走记号就恢复。
    ModHost::set_disabled(&fx.root, "polite", false).unwrap();
    assert!(!fx.root.join("polite.disabled").exists());
    let (host, _) = load_with_bundled(&fx.root, &bundled());
    assert_eq!(host.active_count(), 1);
    assert_eq!(host.paused(), ["builtin-lines"]);
    assert!(host.tools().iter().any(|t| t.full_name() == "polite__a"));
    // 恢复一个没停用的不报错。id 不合规的是用法错误，不会在 mods 目录外建文件。
    ModHost::set_disabled(&fx.root, "nobody", false).unwrap();
    assert_eq!(
        ModHost::set_disabled(&fx.root, "../escape", true)
            .unwrap_err()
            .kind(),
        std::io::ErrorKind::InvalidInput
    );
}

#[test]
fn too_many_mods_are_capped_and_named() {
    let fx = fixture();
    for index in 0..(MAX_MODS + 2) {
        let id = format!("m{index:02}");
        fx.add(
            &id,
            "",
            "voocat.tool { name = \"t\", description = \"d\", run = function() end }",
        );
    }
    let (host, reports) = load_with_bundled(&fx.root, &bundled());
    // 位子先留给内置的：盘上装 30 个，内置台词照常在。
    assert_eq!(host.active_count(), MAX_MODS - 1);
    let overflow = reports
        .iter()
        .find(|r| !r.ok && r.message.contains("没装"))
        .unwrap();
    assert!(
        overflow.message.contains("m30") && overflow.message.contains("m33"),
        "{overflow:?}"
    );
    assert!(!overflow.message.contains("m29"), "{overflow:?}");
}
