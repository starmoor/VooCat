//! 宿主单模检查、隐藏目录过滤、配色权限与多配色包顺位加载测试。

use std::time::Instant;

use serde_json::json;

use super::super::*;
use crate::testkit::{Fixture, fixture};

fn load_plain(fx: &Fixture) -> (ModHost, Vec<ModReport>) {
    ModHost::load(&fx.root, Fixture::plain_host_fns())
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
