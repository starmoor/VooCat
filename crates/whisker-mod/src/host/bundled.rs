//! 内置 mod 的测试：从编进程序的文本里装、盘上的同 id 目录压过它、记号文件停用、个数上限留位子。

use std::{path::Path, rc::Rc};

use serde_json::json;

use super::*;
use crate::testkit::fixture;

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
    let mut too_many: Vec<&str> = reports
        .iter()
        .filter(|report| !report.ok && report.message.contains("mod 太多了"))
        .map(|report| report.id.as_str())
        .collect();
    too_many.sort();
    assert_eq!(too_many, ["m30", "m31", "m32", "m33"], "{reports:?}");
}
