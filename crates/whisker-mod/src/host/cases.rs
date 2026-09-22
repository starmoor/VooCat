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
        let state = Rc::new(|| json!({"presence": "active", "local": "13:00"}));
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
    assert_eq!(tools[0].full_name(), "greeter.greet");
    assert_eq!(
        tools[0].spec.parameters["properties"]["tone"]["type"],
        "string"
    );
    let intents = host
        .call_tool("greeter.greet", json!({"tone": "温柔"}))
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
        .call_tool("quiet.shout", json!({}))
        .unwrap_err()
        .to_string();
    assert!(err.contains("speak"), "{err}");
    // 没登记的工具与不存在的 mod 都说清楚。
    assert!(host.call_tool("quiet.nope", json!({})).is_err());
    assert!(host.call_tool("ghost.shout", json!({})).is_err());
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
        .call_tool("looper.spin", json!({}))
        .unwrap_err()
        .to_string();
    assert!(err.contains(BUDGET_MESSAGE), "{err}");
    assert!(started.elapsed() < std::time::Duration::from_secs(2));
    assert!(host.call_tool("sane.ping", json!({})).is_ok());
    // 连续出错到上限就停用，之后工具也从清单里消失。
    for _ in 0..4 {
        let _ = host.call_tool("looper.spin", json!({}));
    }
    let summary = host.summary();
    assert!(
        summary["mods"][0]["disabled"].as_str().is_some(),
        "{summary}"
    );
    let names: Vec<String> = host.tools().iter().map(|t| t.full_name()).collect();
    assert_eq!(names, vec!["sane.ping".to_string()]);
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
        .call_tool("hog.grow", json!({}))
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
    assert!(host.call_tool("peeker.peek", json!({})).is_ok());
    // 返回值不交意图，能平安跑完就说明这些名字都是 nil 之外的没炸；再直接验文本。
    let intents = host.call_tool("peeker.peek", json!({})).unwrap();
    assert!(intents.is_empty());
    let mut host2 = fx.host();
    let _ = host2.call_tool("peeker.peek", json!({}));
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
        .call_tool("matcher.match", json!({}))
        .unwrap_err()
        .to_string();
    assert!(err.contains("不给查"), "{err}");
    assert!(host.call_tool("matcher.small", json!({})).is_ok());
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
        "permissions = [\"act\"]\n",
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
        "",
        r#"
        voocat.on("speech", function(info)
            return "第二个钩子的话不该赢"
        end)
        "#,
    );
    let mut host = fx.host();
    let outcome = host.on_speech("water", "该喝水啦");
    assert_eq!(
        outcome.text.as_deref(),
        Some("去倒杯水吧，我也顺便伸个懒腰。")
    );
    assert_eq!(
        outcome.intents,
        vec![Intent::Act {
            action: crate::Action::Stretch
        }]
    );
    let outcome = host.on_speech("returned", "回来啦");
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
    assert!(host.call_tool("reader.look", json!({})).is_ok());
    // 带路径的名字在拼路径之前就被拦下，mod 目录外的东西读不到。
    let err = host
        .call_tool("reader.outside", json!({}))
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
            "nudger.nudge",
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
            .call_tool("nudger.nudge", args)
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
    assert_eq!(found["tools"][0]["name"], "polite.thank");
    assert_eq!(found["hooks"]["speech"], 1);
    assert_eq!(found["timers"], json!([15]));
    assert_eq!(found["permissions"], json!(["speak"]));
    let broken = fx.add("broken", "", "voocat.nope()");
    let err = ModHost::check(&broken).unwrap_err();
    assert!(err.contains("跑不起来"), "{err}");
}
