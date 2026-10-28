//! 宿主的测试：登记数到上限就拒、mod 停用后说清楚、`mod check` 只装目标、隐藏目录不算 mod、`voocat.look` 是登记类的。

use std::time::Instant;

use serde_json::json;

use super::*;
use crate::testkit::{Fixture, fixture};

fn load_plain(fx: &Fixture) -> (ModHost, Vec<ModReport>) {
    ModHost::load(&fx.root, Fixture::plain_host_fns())
}

const TOOL: &str = "voocat.tool { name = \"tNAME\", description = \"x\", run = function() end }";

#[test]
fn registrations_are_capped() {
    let fx = fixture();
    let repeat =
        |call: &str, count: usize| -> String { (0..count).map(|_| format!("{call}\n")).collect() };
    let cases = [
        (
            "nine-timers",
            repeat("voocat.every(1, function() end)", 9),
            "voocat.every 最多登记 8 个",
        ),
        (
            "nine-speech",
            repeat("voocat.on(\"speech\", function() end)", 9),
            "voocat.on(\"speech\") 最多登记 8 个",
        ),
        (
            "nine-signal",
            repeat("voocat.on(\"signal\", function() end)", 9),
            "voocat.on(\"signal\") 最多登记 8 个",
        ),
        (
            "five-persona",
            repeat("voocat.persona { style = \"客气\" }", 5),
            "voocat.persona 最多登记 4 个",
        ),
        (
            "seventeen-tools",
            (0..17)
                .map(|i| TOOL.replace("NAME", &i.to_string()))
                .collect::<Vec<_>>()
                .join("\n"),
            "voocat.tool 最多登记 16 个",
        ),
    ];
    for (id, init, _) in &cases {
        fx.add(id, "", init);
    }
    // 正好到上限的放行。
    let at_limit = format!(
        "{}\n{}",
        (0..16)
            .map(|i| TOOL.replace("NAME", &i.to_string()))
            .collect::<Vec<_>>()
            .join("\n"),
        repeat("voocat.every(1, function() end)", 8),
    );
    fx.add("zz-at-limit", "", &at_limit);
    let (host, reports) = load_plain(&fx);
    for (id, _, needle) in &cases {
        let report = reports.iter().find(|r| r.id == *id).unwrap();
        assert!(!report.ok, "{id} 不该装上");
        assert!(report.message.contains(needle), "{id}: {}", report.message);
    }
    assert!(reports.iter().any(|r| r.id == "zz-at-limit" && r.ok));
    assert_eq!(host.tools().len(), 16);
    assert_eq!(host.summary()["mods"][0]["timers"], 8);
}

#[test]
fn a_tool_schema_is_capped() {
    let fx = fixture();
    fx.add(
        "wordy",
        "",
        &format!(
            "voocat.tool {{ name = \"t\", description = \"x\", run = function() end, parameters = {{ type = \"object\", description = \"{}\" }} }}",
            "长".repeat(3000)
        ),
    );
    let (_, reports) = load_plain(&fx);
    assert!(!reports[0].ok);
    assert!(
        reports[0].message.contains("parameters 太大"),
        "{}",
        reports[0].message
    );
}

#[test]
fn a_disabled_mod_says_so_and_its_remaining_hooks_do_not_run() {
    let fx = fixture();
    fx.add(
        "clumsy",
        "",
        r#"
        for i = 1, 8 do
            voocat.on("signal", function() error("手滑") end)
        end
        voocat.tool { name = "ping", description = "x", run = function() error("炸") end }
        "#,
    );
    let mut host = fx.host();
    // 八个钩子都出错：第五个到线就停，后三个不再跑，所以只攒下五条错。
    host.on_signal("booted", json!({}));
    let failures = host.take_failures();
    assert_eq!(failures.len(), 5, "{failures:?}");
    let last = failures[4].to_string();
    assert!(
        last.contains("连续第 5 次") && last.contains("已停用") && last.contains("手滑"),
        "{last}"
    );
    let fourth = failures[3].to_string();
    assert!(
        fourth.contains("连续第 4 次") && !fourth.contains("已停用"),
        "{fourth}"
    );
    // 报出去的错说停了，不是不认识。
    let error = host.call_tool("clumsy__ping", json!({})).unwrap_err();
    assert!(
        matches!(&error, ModError::Disabled { mod_id, reason } if mod_id == "clumsy" && reason.contains("手滑")),
        "{error}"
    );
    assert!(
        error.to_string().contains("已停用") && error.to_string().contains("mod reload"),
        "{error}"
    );
    // mod list 里带着原因，不带那句“已停用”的重复话。
    let disabled = host.summary()["mods"][0]["disabled"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(
        disabled.contains("手滑") && !disabled.contains("已停用"),
        "{disabled}"
    );
    // 重载后恢复。
    let reports = host.reload();
    assert!(reports.iter().all(|r| r.ok));
    assert_eq!(host.active_count(), 1);
    assert!(host.summary()["mods"][0]["disabled"].is_null());
    assert!(
        host.call_tool("clumsy__ping", json!({}))
            .is_err_and(|e| !matches!(e, ModError::Disabled { .. }))
    );
}

#[test]
fn timers_stop_running_once_the_mod_is_disabled() {
    let fx = fixture();
    let init: String = (0..8)
        .map(|_| "voocat.every(1, function() error(\"炸\") end)")
        .collect::<Vec<_>>()
        .join("\n");
    fx.add("boom", "", &init);
    let mut host = fx.host();
    host.timers_due(fx.now.get() + 60_000);
    assert_eq!(host.take_failures().len(), 5, "第五个到线就停");
}

#[test]
fn check_loads_only_the_target() {
    let fx = fixture();
    let target = fx.add(
        "target",
        "",
        "voocat.tool { name = \"ok\", description = \"没事\", run = function() end }",
    );
    // 邻居的 init.lua 把五百万条指令跑满才停，装了它就慢得量得出来。
    fx.add(
        "zz-neighbor",
        "budget = { instructions = 5000000 }\n",
        "while true do end",
    );
    let started = Instant::now();
    let (_, reports) = load_plain(&fx);
    let with_neighbor = started.elapsed();
    assert!(reports.iter().any(|r| r.id == "zz-neighbor" && !r.ok));
    let started = Instant::now();
    let found = ModHost::check(&target).unwrap();
    let alone = started.elapsed();
    assert_eq!(found["id"], "target");
    assert!(
        alone * 3 < with_neighbor,
        "check 用了 {alone:?}，连邻居一起装要 {with_neighbor:?}，说明邻居也跑了"
    );
}

#[test]
fn check_judges_the_directory_name_as_it_is_on_disk() {
    let fx = fixture();
    fx.add(
        "target",
        "",
        "voocat.tool { name = \"ok\", description = \"没事\", run = function() end }",
    );
    // 大小写敲错：目录按磁盘上的真实写法找到，照样装得上。
    let wrong_case = ModHost::check(&fx.root.join("TARGET"));
    assert!(wrong_case.is_ok(), "{wrong_case:?}");
    // 目录在磁盘上的写法与清单里的 id 不一致：用户照 id 敲，也该得到实例装载时会给的那句话。
    let misplaced = fx.add(
        "night-owl",
        "",
        "voocat.tool { name = \"ok\", description = \"没事\", run = function() end }",
    );
    let renamed = misplaced.with_file_name("Night-Owl");
    std::fs::rename(&misplaced, &renamed).unwrap();
    let err = ModHost::check(&misplaced).unwrap_err();
    assert!(
        err.contains("目录名 Night-Owl 与清单里的 id night-owl 不一致"),
        "{err}"
    );
    let err = ModHost::check(&fx.root.join("no-such-mod")).unwrap_err();
    assert!(err.contains("里没有"), "{err}");
}

#[test]
fn hidden_directories_are_not_mods() {
    let fx = fixture();
    fx.add(
        "real",
        "",
        "voocat.tool { name = \"ok\", description = \"没事\", run = function() end }",
    );
    // 导入到一半的暂存目录与换下来的旧版也是点开头。
    for (name, text) in [
        (".git", "id = \"x\"\n"),
        ("__MACOSX", "not lua"),
        (".staging-123", "not lua"),
        (".replaced-old-123", "id = \"x\"\n"),
    ] {
        let dir = fx.root.join(name);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("mod.toml"), text).unwrap();
    }
    std::fs::write(fx.root.join(".DS_Store"), "").unwrap();
    let (host, reports) = load_plain(&fx);
    assert_eq!(reports.len(), 1, "{reports:?}");
    assert_eq!(reports[0].id, "real");
    assert_eq!(host.tools().len(), 1);
}

#[test]
fn look_is_a_registration_that_needs_the_appearance_permission() {
    let fx = fixture();
    fx.add(
        "painter",
        "permissions = [\"appearance\"]\n",
        "voocat.look { body = \"#ffcc66\" }",
    );
    fx.add("plain", "", "voocat.look { body = \"#ffcc66\" }");
    fx.add(
        "late",
        "permissions = [\"appearance\"]\n",
        "voocat.tool { name = \"x\", description = \"x\", run = function() voocat.look {} end }",
    );
    let (mut host, reports) = load_plain(&fx);
    let by_id = |id: &str| reports.iter().find(|r| r.id == id).unwrap();
    assert!(by_id("painter").ok, "{}", by_id("painter").message);
    assert_eq!(
        host.look_overrides(),
        vec![("painter".to_string(), json!({"body": "#ffcc66"}))]
    );
    assert!(
        by_id("plain").message.contains("appearance"),
        "{}",
        by_id("plain").message
    );
    // 回调里调不了：登记类只在 init.lua 里有效。
    let late = host
        .call_tool("late__x", json!({}))
        .unwrap_err()
        .to_string();
    assert!(late.contains("只能在 init.lua 里登记"), "{late}");
}

#[test]
fn check_hands_out_the_palette_so_the_command_line_can_vet_it() {
    // `voocat mod check` 从这份报告里取 look 去验颜色。报告里不带它，写错的配色要到装进实例才发现。
    let fx = fixture();
    let painted = fx.add(
        "painter",
        "permissions = [\"appearance\"]\n",
        "voocat.look { fur = \"#5b5f7a\", eye = \"#f4d35e\" }",
    );
    let found = ModHost::check(&painted).unwrap();
    assert_eq!(found["look"], json!({"fur": "#5b5f7a", "eye": "#f4d35e"}));
    let plain = fx.add(
        "plain",
        "",
        "voocat.tool { name = \"x\", description = \"x\", run = function() end }",
    );
    assert!(ModHost::check(&plain).unwrap()["look"].is_null());
}

#[test]
fn the_examples_in_the_repository_still_load() {
    // 文档让作者照着 examples/mods 抄，它们自己得装得上。
    let examples = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/mods");
    for id in [
        "night-owl",
        "polite-cat",
        "shadow-cat",
        "summer-soda",
        "winter-snow",
    ] {
        let found = ModHost::check(&examples.join(id))
            .unwrap_or_else(|message| panic!("{id} 装不上：{message}"));
        assert_eq!(found["id"], id, "{found}");
    }
    for id in ["shadow-cat", "summer-soda", "winter-snow"] {
        let found = ModHost::check(&examples.join(id)).unwrap();
        assert_eq!(found["look"].as_object().map(serde_json::Map::len), Some(8));
    }
    assert_eq!(
        ModHost::check(&examples.join("polite-cat")).unwrap()["tools"][0]["name"],
        "polite-cat__compliment"
    );
}

#[test]
fn multiple_palette_mods_follow_sorted_load_order() {
    // 多配色包共存时按目录名排序装载，前者优先（运行时 `Mods::look` 取 `.next()`）。
    let examples = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/mods");
    let (host, reports) = ModHost::load(&examples, Fixture::plain_host_fns());
    assert!(reports.iter().all(|r| r.ok), "{reports:?}");
    let overrides = host.look_overrides();
    let order: Vec<&str> = overrides.iter().map(|(id, _)| id.as_str()).collect();
    assert_eq!(order, vec!["shadow-cat", "summer-soda", "winter-snow"]);

    // 临时目录复制两个季节配色包：停用排在前面的 `summer-soda` 后，`winter-snow` 顺位生效，
    // 且两者的 `speech` 钩子仅改写约定的季节提醒、不拦截 `hungry`。
    let fx = fixture();
    for id in ["winter-snow", "summer-soda"] {
        let dst = fx.root.join(id);
        std::fs::create_dir_all(&dst).unwrap();
        for file in ["mod.toml", "init.lua"] {
            std::fs::copy(examples.join(id).join(file), dst.join(file)).unwrap();
        }
    }
    let (mut host, reports) = load_plain(&fx);
    assert!(reports.iter().all(|r| r.ok), "{reports:?}");
    assert_eq!(host.look_overrides()[0].0, "summer-soda");
    assert_eq!(host.look_overrides()[1].0, "winter-snow");
    assert!(host.on_speech("water", "", json!({})).text.is_some());
    assert!(host.on_speech("morning", "", json!({})).text.is_some());
    assert!(host.on_speech("hungry", "", json!({})).text.is_none());

    ModHost::set_disabled(&fx.root, "summer-soda", true).unwrap();
    let reports = host.reload();
    assert!(reports.iter().all(|r| r.ok), "{reports:?}");
    let after = host.look_overrides();
    assert_eq!(after.len(), 1);
    assert_eq!(after[0].0, "winter-snow");
    assert!(host.on_speech("water", "", json!({})).text.is_some());
}

#[test]
fn an_out_of_memory_callback_does_not_poison_the_next_one() {
    // 2026-12-15 实测，不挂钩子、不包装的原味 mlua 也一样：在内存上限上报过一次内存不够之后，
    // 同一个 Lua 状态里接下来的大块分配会接着报内存不够，收得回的垃圾也不收，直到有一次正常的 GC 步骤。
    // 不处理的话一次内存越线会连成好几次失败，mod 被冤枉停用。
    let fx = fixture();
    fx.add(
        "hog",
        "permissions = [\"speak\"]\nbudget = { memory_mb = 1 }\n",
        r#"
        voocat.tool { name = "grow", description = "吃内存", run = function()
            local big = string.rep("a", 200000) .. "needle"
            local keep = {}
            for i = 1, 100000 do keep[i] = string.gmatch(big, "needle") end
        end }
        voocat.tool { name = "after", description = "之后再要一块大的", run = function()
            voocat.say(tostring(#string.rep("x", 100000)))
        end }
        "#,
    );
    let mut host = fx.host();
    let error = host
        .call_tool("hog__grow", json!({}))
        .err()
        .unwrap_or_else(|| panic!("吃内存的回调本该报内存不够"));
    assert!(error.to_string().contains("not enough memory"), "{error}");
    // 上一段留下的全是垃圾：下一次回调要一块大的，不该再报内存不够。
    let intents = host
        .call_tool("hog__after", json!({}))
        .unwrap_or_else(|e| panic!("被上一次的内存错连累了：{e}"));
    assert_eq!(
        intents,
        vec![Intent::Say {
            text: "100000".into()
        }]
    );
}

#[test]
fn only_consecutive_failures_count_toward_disabling() {
    // 文档与报错都说“连续”：平安跑完一次就清零，隔三差五错一次的 mod 不该被停用。
    let fx = fixture();
    fx.add(
        "flaky",
        "",
        r#"
        voocat.tool { name = "ping", description = "时好时坏", run = function(args)
            if args.fail then error("手滑") end
        end }
        "#,
    );
    let mut host = fx.host();
    for _ in 0..3 {
        for _ in 0..4 {
            assert!(
                host.call_tool("flaky__ping", json!({"fail": true}))
                    .is_err()
            );
        }
        assert!(host.call_tool("flaky__ping", json!({})).is_ok());
    }
    let summary = host.summary();
    assert!(summary["mods"][0]["disabled"].is_null(), "{summary}");
    assert_eq!(summary["mods"][0]["failures"], 0, "{summary}");
    for _ in 0..5 {
        assert!(
            host.call_tool("flaky__ping", json!({"fail": true}))
                .is_err()
        );
    }
    let summary = host.summary();
    assert!(summary["mods"][0]["disabled"].is_string(), "{summary}");
}

#[test]
fn rewriting_a_line_through_the_speech_hook_needs_the_speak_permission() {
    // 交回一句新话等于让猫说话。不查的话什么权限都不声明的 mod 也能把任意一句话放进猫嘴里。
    let fx = fixture();
    let hooks = r#"
        voocat.on("speech", function() return "改写的话" end)
        voocat.on("speech", function() voocat.act("stretch") end)
        voocat.on("speech", function() return "   " end)
        "#;
    fx.add("mute", "permissions = [\"act\"]\n", hooks);
    fx.add("loud", "permissions = [\"speak\", \"act\"]\n", hooks);
    let mut host = fx.host();
    let outcome = host.on_speech("water", "该喝水啦", json!({}));
    assert_eq!(outcome.text.as_deref(), Some("改写的话"));
    // 没声明 speak 的那个：第一个钩子越权作废，交回空白的不算说话，动作照做。声明了的两个钩子都算。
    assert_eq!(
        outcome.intents,
        vec![
            Intent::Act {
                action: crate::Action::Stretch
            },
            Intent::Act {
                action: crate::Action::Stretch
            }
        ]
    );
    let failures = host.take_failures();
    assert_eq!(failures.len(), 1, "{failures:?}");
    let text = failures[0].to_string();
    assert!(
        text.contains("没有 speak") && text.contains("mod mute"),
        "{text}"
    );
}

#[test]
fn only_the_first_so_many_mods_are_loaded() {
    let fx = fixture();
    let tool = "voocat.tool { name = \"ok\", description = \"没事\", run = function() end }";
    for i in 0..40 {
        fx.add(&format!("m{i:02}"), "", tool);
    }
    let (host, reports) = load_plain(&fx);
    assert_eq!(reports.iter().filter(|r| r.ok).count(), MAX_MODS);
    let refused: Vec<&ModReport> = reports.iter().filter(|r| !r.ok).collect();
    assert_eq!(refused.len(), 40 - MAX_MODS);
    assert_eq!(refused[0].id, "m32");
    assert!(
        refused[0].message.contains("最多装 32"),
        "{}",
        refused[0].message
    );
    assert_eq!(host.tools().len(), MAX_MODS);
    // 只检查一个的 mod check 不受这个上限管。
    assert!(ModHost::check(&fx.root.join("m39")).is_ok());
}
