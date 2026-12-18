//! `voocat mod` 与 `sim-tool` 命令的格式化、参数校验及脚手架单元测试。

use super::*;

#[test]
fn mod_list_describes_loaded_and_failed_mods() {
    let value = json!({
        "ok": true,
        "mods": [{"id": "night-owl", "name": "夜猫子", "version": "0.1.0", "tools": 0, "hooks": 0,
                  "timers": 1, "permissions": ["speak", "state"], "disabled": null}],
        "failed": [{"id": "broken", "message": "init.lua 跑不起来：x"}]
    });
    let loaded = describe_mods(&value["mods"]);
    assert!(
        loaded.contains("night-owl 夜猫子 0.1.0：工具 0 钩子 0 定时器 1"),
        "{loaded}"
    );
    assert!(loaded.contains("权限 [speak state]"), "{loaded}");
    assert_eq!(
        describe_failed(&value["failed"]),
        "broken 没装上：init.lua 跑不起来：x"
    );
    // 停用的带着原因。
    let mut stopped = value.clone();
    stopped["mods"][0]["disabled"] = json!("定时器出错：预算用完");
    assert!(describe_mods(&stopped["mods"]).contains("已停用：定时器出错"),);
    // 没装上任何东西时不该冒出 null。条目缺字段、整份是 null 或空数组也一样。
    assert_eq!(describe_mods(&json!(null)), "");
    assert_eq!(describe_mods(&json!([])), "");
    assert_eq!(describe_failed(&json!([])), "");
    let bare = describe_mods(&json!([{}]));
    assert!(!bare.contains("null"), "{bare}");
    assert!(bare.contains("工具 0 钩子 0 定时器 0 权限 []"), "{bare}");
    let checked = describe_check(&json!({"id": "x", "tools": null, "timers": null}));
    assert!(
        checked.contains("钩子 speech 0 个，signal 0 个") && !checked.contains("null"),
        "{checked}"
    );
}

#[test]
fn check_output_names_what_the_mod_registered() {
    let report = json!({
        "id": "polite-cat", "name": "客气猫", "version": "0.1.0",
        "tools": [{"name": "polite-cat__compliment", "description": "夸主人一句"}],
        "hooks": {"speech": 1, "signal": 0},
        "timers": []
    });
    let text = describe_check(&report);
    assert!(text.contains("polite-cat 客气猫 0.1.0 装得上"), "{text}");
    assert!(
        text.contains("工具 polite-cat__compliment：夸主人一句"),
        "{text}"
    );
    assert!(text.contains("钩子 speech 1 个，signal 0 个"), "{text}");
    assert!(!text.contains("定时器"), "{text}");
}

#[test]
fn sim_tool_rejects_bad_args_before_touching_the_instance() {
    // --args 写错了、不是对象、缺名字，都是用法错误，在连实例之前就报出来。
    for args in [
        vec!["--name", "x", "--args", "{oops"],
        vec!["--name", "x", "--args", "7"],
        vec!["--name", "x", "--args", "[1]"],
        vec!["--args", "{}"],
        vec!["--name", " "],
    ] {
        let args: Vec<String> = std::iter::once("sim-tool")
            .chain(args)
            .map(str::to_string)
            .collect();
        assert!(crate::cli::dispatch(&args).is_err(), "{args:?}");
    }
}

#[test]
fn mod_init_generates_valid_mod_and_schema_parses() {
    let parsed: Value = serde_json::from_str(MOD_SCHEMA_JSON).unwrap();
    assert_eq!(parsed["type"], "object");
    let root = std::env::temp_dir().join(format!("voocat-mod-init-{}", std::process::id()));
    let dir = root.join("hello-cat");
    let _ = std::fs::remove_dir_all(&root);
    let bad_opts = Opts::parse(&["--out", root.to_str().unwrap()], &["out"], &[]).unwrap();
    assert!(init(Some("hello-cat"), &bad_opts, false).is_err());
    let opts = Opts::parse(
        &[
            "--out",
            dir.to_str().unwrap(),
            "--name",
            "测试猫",
            "--author",
            "QA",
        ],
        &["out", "name", "author"],
        &["force"],
    )
    .unwrap();
    assert_eq!(init(Some("hello-cat"), &opts, false).unwrap(), 0);
    let report = whisker_mod::ModHost::check(&dir).unwrap();
    assert_eq!(report["id"], "hello-cat");
    // 非空目录未加 --force 应拒绝覆盖。
    assert!(init(Some("hello-cat"), &opts, false).is_err());

    // v2 pools 零 Lua 模板应通过 ModHost::check 且不生成 init.lua。
    let pools_dir = root.join("my-pools");
    let pools_opts = Opts::parse(
        &[
            "--out",
            pools_dir.to_str().unwrap(),
            "--template",
            "pools",
            "--author",
            "QA",
        ],
        &["out", "name", "author", "template"],
        &["force"],
    )
    .unwrap();
    assert_eq!(init(Some("my-pools"), &pools_opts, false).unwrap(), 0);
    assert!(pools_dir.join("pools.toml").is_file());
    assert!(!pools_dir.join("init.lua").exists());
    let pools_report = whisker_mod::ModHost::check(&pools_dir).unwrap();
    assert_eq!(pools_report["id"], "my-pools");
    assert_eq!(pools_report["api_version"], 2);

    // v2 sprites 零 Lua 模板应通过 ModHost::check，且 assets/idle.png 可解码为 2 帧 16×16。
    let sprites_dir = root.join("my-sprites");
    let sprites_opts = Opts::parse(
        &[
            "--out",
            sprites_dir.to_str().unwrap(),
            "--template",
            "sprites",
        ],
        &["out", "name", "author", "template"],
        &["force"],
    )
    .unwrap();
    assert_eq!(init(Some("my-sprites"), &sprites_opts, false).unwrap(), 0);
    assert!(sprites_dir.join("sprites.toml").is_file());
    assert!(!sprites_dir.join("init.lua").exists());
    let sprites_report = whisker_mod::ModHost::check(&sprites_dir).unwrap();
    assert_eq!(sprites_report["id"], "my-sprites");
    assert_eq!(sprites_report["api_version"], 2);
    let png_bytes = std::fs::read(sprites_dir.join("assets").join("idle.png")).unwrap();
    let strip =
        whisker_render::sprite_pack::SpriteStrip::from_png_strip(&png_bytes, 2, (0, 0)).unwrap();
    assert_eq!(strip.frame_count(), 2);
    assert_eq!(
        (strip.frame_at(0.0).width, strip.frame_at(0.0).height),
        (16, 16)
    );

    // 未知 --template 应返回 InvalidInput（退出码 2）。
    let bad_tpl_dir = root.join("bad-tpl");
    let bad_tpl_opts = Opts::parse(
        &["--out", bad_tpl_dir.to_str().unwrap(), "--template", "nope"],
        &["out", "name", "author", "template"],
        &["force"],
    )
    .unwrap();
    let err = init(Some("bad-tpl"), &bad_tpl_opts, false).unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::InvalidInput, "{err}");
    assert!(!bad_tpl_dir.exists());

    // 三种模板生成的目录均应通过离线冒烟校验，且 sprites 静态报告包含序列帧摘要。
    for (label, target) in [
        ("lua", &dir),
        ("pools", &pools_dir),
        ("sprites", &sprites_dir),
    ] {
        let smoke_report = smoke::smoke_check_dir(target);
        assert!(
            smoke_report.ok
                && smoke_report.failures.is_empty()
                && !smoke_report.disabled_during_smoke,
            "{label} 离线冒烟失败：{smoke_report:?}"
        );
    }
    let (_, static_report) = smoke::check_static(&sprites_dir).unwrap();
    let desc = format::describe_check(&static_report);
    assert!(desc.contains("序列帧 idle（2 帧 @ 4 fps）"), "{desc}");

    let _ = std::fs::remove_dir_all(&root);
}
