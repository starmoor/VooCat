//! 命令行子命令解析、选项校验与退出码约定单元测试。
//! 子模块导航：静态源码一致性检查 `static_checks`。

use super::*;

mod static_checks;

#[test]
fn values_flags_and_errors() {
    let parse = |args: &[&str]| Opts::parse(args, &["id", "x", "y", "out"], &["headless"]);
    // 负数是值，不是选项。
    let o = parse(&["--x", "-5", "--y", "3"]).unwrap();
    assert_eq!(o.number::<i32>("x").unwrap(), Some(-5));
    assert!(parse(&["--headless"]).unwrap().has("headless"));
    // 带值选项缺值、撞上另一个选项，都报错，不悄悄退回默认值。
    assert!(parse(&["--out"]).is_err());
    assert!(parse(&["--out", "--id"]).is_err());
    assert!(parse(&["--nope"]).is_err());
    assert!(parse(&["extra"]).is_err());
    // 重复给时以第一次为准。
    assert_eq!(
        parse(&["--id", "a", "--id", "b"]).unwrap().get("id"),
        Some("a")
    );
}

#[test]
fn run_options_edges() {
    let parse = |args: &[&str]| Opts::parse(args, RUN_VALUES, RUN_FLAGS).unwrap();
    assert!(run_options(&parse(&["--x", "1"])).is_err());
    assert_eq!(
        run_options(&parse(&["--x", "1", "--y", "2"])).unwrap().pos,
        Some((1, 2))
    );
    assert_eq!(run_options(&parse(&[])).unwrap().pos, None);
    assert!(run_options(&parse(&["--duration", "inf"])).is_err());
    assert_eq!(
        run_options(&parse(&["--duration", "-3"])).unwrap().duration,
        Some(Duration::ZERO)
    );
    for bad in ["nan", "0", "-1", "17", "abc"] {
        assert!(run_options(&parse(&["--scale", bad])).is_err(), "{bad}");
    }
    assert_eq!(
        run_options(&parse(&["--scale", "1.5"])).unwrap().scale,
        Some(1.5)
    );
}

#[test]
fn exit_codes_follow_the_contract() {
    // 用法错误上抛，main 记 2。
    assert!(dispatch(&["status".into(), "--nope".into()]).is_err());
    assert!(dispatch(&["status".into(), "--out".into()]).is_err());
    assert!(dispatch(&["run".into(), "--x".into(), "1".into()]).is_err());
    // 没有实例可问记 4。headless 平台与 Windows 一样报 NotFound。
    #[cfg(not(windows))]
    {
        for args in [
            &["status"][..],
            &["--json", "status"],
            &["sim-windows", "--windows", "[]"],
            &["--json", "sim-windows", "--windows", "[]"],
            &["sim-windows", "--clear", "--json"],
            &["dump-terrain"],
            &["dump-terrain", "--out", "-", "--json"],
        ] {
            let v: Vec<String> = args.iter().map(|s| s.to_string()).collect();
            assert_eq!(dispatch(&v).unwrap(), 4, "{args:?}");
        }
    }
    // --json 放在子命令前后都认。
    assert_eq!(dispatch(&["version".into(), "--json".into()]).unwrap(), 0);
    // 数值选项写错、提醒的子命令与选项不对，都是用法错误，在连实例、动文件之前就报出来。
    let usage_errors: &[&[&str]] = &[
        &["sim-clock", "--offset-secs", "abc"],
        &["sim-clock", "--offset-secs", "1", "--secs", "x"],
        &["sim-password"],
        &["sim-password", "maybe"],
        &["sim-password", "--id", "cat-1"],
        &["sim-windows"],
        &["sim-windows", "--windows", "[]", "--clear"],
        &["sim-windows", "--windows", "{}"],
        &["sim-windows", "--windows", "not-json"],
        &["dump-terrain", "--out"],
        &["dump-terrain", "--out", ""],
        &["dump-terrain", "--out", "   "],
        &["dump-terrain", "--from-file", "a"],
        &["dump-terrain", "--svg", "b"],
        &[
            "dump-terrain",
            "--from-file",
            "a",
            "--svg",
            "b",
            "--out",
            "c",
        ],
        &["dump-terrain", "--from-file", " ", "--svg", "b"],
        &["dump-terrain", "--from-file", "a", "--svg", ""],
        &["dump-terrain", "--nope"],
        &["sim-jump", "--target", "abc"],
        &["sim-session", "--what", "lock", "--ago-ms", "-1"],
        &["reminder", "nope"],
        &["reminder", "list", "--instance", "cat-1"],
        &["reminder", "add", "--text", "hi"],
        &["reminder", "remove", "--id", "cat-1"],
        &["reminder", "remove"],
        // chat 缺话、空话，llm 只认 ping 且不收选项。
        &["chat"],
        &["chat", "--text", " \n "],
        &["chat", "--nope"],
        &["llm"],
        &["llm", "ping", "--nope"],
        &["settings"],
        &["settings", "nope"],
        &["settings", "show", "--nope"],
        &["settings", "set"],
        &["settings", "set", "--volume", "120"],
        &["settings", "set", "--muted", "maybe"],
        &["settings", "set", "--wander", "always"],
        &["settings", "set", "--window-terrain", "maybe"],
        &["instance"],
        &["instance", "nope"],
        &["instance", "stop"],
        &["instance", "start", "--id", ".."],
        &["bench", "--hours", "0"],
        &["bench", "--hours", "200"],
        &["bench", "--frames", "0"],
        &["bench", "--scale", "5"],
        &["usage", "--summary", "--days", "0"],
        &["usage", "--summary", "--days", "99"],
        &["usage", "--date", "not-a-date"],
        &["usage", "--tokens", "--summary"],
        &["usage", "--tokens", "--days", "7"],
        &["usage", "--tokens", "--summary", "--days", "7"],
        &["usage", "--tokens", "--date", "not-a-date"],
        &["usage", "--llm"],
        &["usage", "--llm", "--date", "2026-12-18"],
        &["usage", "--tokens", "--llm"],
        &["usage", "--tokens", "--summary", "--llm"],
        &["usage", "--nope"],
        &["mod", "init", "demo-cat", "--template", "unknown"],
        &["pomodoro"],
        &["pomodoro", "nope"],
        &["pomodoro", "start", "--preset", "15/3"],
        &[
            "pomodoro", "start", "--preset", "25/5", "--focus", "20", "--break", "5",
        ],
        &["pomodoro", "start", "--preset", "50/10", "--focus", "20"],
        &["pomodoro", "start", "--focus", "20"],
        &["pomodoro", "start", "--break", "5"],
        &["pomodoro", "start", "--focus", "0", "--break", "5"],
        &["pomodoro", "start", "--focus", "200", "--break", "5"],
        &["pomodoro", "pause", "--preset", "25/5"],
        &["replay"],
        &["replay", "--sample"],
        &["replay", "--sample", ""],
        &["replay", "a.ndjson", "--sample", "b.ndjson"],
        &["replay", "--sample", "b.ndjson", "--steps", "5"],
        &["replay", "--sample", "b.ndjson", "--no-check"],
        &["replay", "a.ndjson", "--steps", "abc"],
        &["replay", "a.ndjson", "--nope"],
    ];
    // mod 的三个子命令：check 要给目录，list 与 reload 不收位置参数；sim-tool 要给名字。
    let mod_usage_errors: &[&[&str]] = &[
        &["mod"],
        &["mod", "nope"],
        &["mod", "check"],
        &["mod", "check", "--nope"],
        &["mod", "list", "extra"],
        &["mod", "import"],
        &["mod", "export"],
        &["mod", "export", ".."],
        &["mod", "import", "x.zip", "--nope"],
        &["mod", "disable"],
        &["mod", "enable", ".."],
        &["mod", "remove"],
        &["mod", "remove", "--id", "cat-2"],
        &["mod", "remove", "--nope"],
        &["mod", "remove", ".."],
        &["mod", "remove", "../escape"],
        &["mod", "remove", "x", "extra"],
        &["mod", "remove", "x", "--nope"],
        // mod 的子命令选实例只用 --id，与 status、mod list 一致。--instance 是提醒那边的叫法。
        &["mod", "import", "x.zip", "--instance", "cat-2"],
        &["mod", "disable", "x", "--instance", "cat-2"],
        &["mod", "enable", "x", "--instance", "cat-2"],
        &["mod", "remove", "x", "--instance", "cat-2"],
        &["sim-tool"],
        &["sim-tool", "--name", "x", "--args", "not json"],
        &["sim-tool", "--name", "x", "--args", "[1]"],
    ];
    for args in usage_errors.iter().chain(mod_usage_errors) {
        let args: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        assert!(dispatch(&args).is_err(), "{args:?}");
    }
    // --instance 是实例，--id 是提醒编号，两边各认各的选项。
    let parse = |args: &[&str], options: &[&str]| Opts::parse(args, options, &[]).is_ok();
    assert!(parse(&["--instance", "cat-2"], &["id", "instance"]));
    assert!(parse(
        &["--instance", "cat-2"],
        &["text", "every", "from", "to", "instance"]
    ));
    assert!(!parse(
        &["--id", "r1"],
        &["text", "every", "from", "to", "instance"]
    ));
    assert!(!parse(&["--instance", "cat-2"], &["id"]));
    // 核对 sim-windows 的用法错误确实命中命令校验而非误报多余位置参数。
    let err_obj = dispatch(&["sim-windows".into(), "--windows".into(), "{}".into()]).unwrap_err();
    assert!(err_obj.contains("数组"), "{err_obj}");
    let err_bad =
        dispatch(&["sim-windows".into(), "--windows".into(), "not-json".into()]).unwrap_err();
    assert!(err_bad.contains("合法 JSON"), "{err_bad}");
    let err_both = dispatch(&[
        "sim-windows".into(),
        "--windows".into(),
        "[]".into(),
        "--clear".into(),
    ])
    .unwrap_err();
    assert!(err_both.contains("用法"), "{err_both}");
    let err_wf = dispatch(&[
        "sim-windows".into(),
        "--windows".into(),
        "[]".into(),
        "--file".into(),
        "-".into(),
    ])
    .unwrap_err();
    assert!(err_wf.contains("用法"), "{err_wf}");
    let err_fc = dispatch(&[
        "sim-windows".into(),
        "--file".into(),
        "-".into(),
        "--clear".into(),
    ])
    .unwrap_err();
    assert!(err_fc.contains("用法"), "{err_fc}");
    let stdin_opts = Opts::parse(&["--file", "-"], &["id", "windows", "file"], &["clear"]).unwrap();
    assert_eq!(stdin_opts.get("file"), Some("-"));
    let dump_out = Opts::parse(&["--out", "-"], &["id", "out"], &[]).unwrap();
    assert_eq!(dump_out.get("out"), Some("-"));
    let err_empty = dispatch(&["dump-terrain".into(), "--out".into(), "".into()]).unwrap_err();
    assert!(err_empty.contains("不能为空"), "{err_empty}");

    // mod remove 合法参数形态与内置 mod 拒绝（内置 mod 在触盘前拦截，退出码为 1）。
    assert_eq!(
        dispatch(&["mod".into(), "remove".into(), "default-lines".into()]).unwrap(),
        1
    );
    assert_eq!(
        dispatch(&[
            "mod".into(),
            "remove".into(),
            "default-lines".into(),
            "--id".into(),
            "cat-2".into(),
            "--json".into(),
        ])
        .unwrap(),
        1
    );
    let mod_usage = dispatch(&["mod".into(), "nope".into()]).unwrap_err();
    assert!(mod_usage.contains("remove <id>"), "{mod_usage}");

    // DeepSeek 优先的供应商提示顺序。
    let settings_usage = dispatch(&["settings".into(), "nope".into()]).unwrap_err();
    assert!(
        settings_usage.contains("[--provider deepseek|glm|custom]"),
        "{settings_usage}"
    );
    assert!(USAGE.contains("mod remove <id>"));
    assert!(USAGE.contains("--template lua|pools|sprites"));
    assert!(USAGE.contains("--tokens"));
    assert!(USAGE.contains("--llm"));
    assert!(USAGE.contains("[--planet deepseek|glm|custom]"));
    assert!(USAGE.contains("--provider deepseek|glm|custom"));
    assert!(!USAGE.contains("glm|deepseek"));
    let tok_opts = Opts::parse(
        &["--tokens", "--day", "2026-12-18"],
        &["day", "date", "days"],
        &["summary", "tokens", "llm"],
    )
    .unwrap();
    assert!(tok_opts.has("tokens"));
    assert_eq!(tok_opts.get("day"), Some("2026-12-18"));
    let llm_opts = Opts::parse(
        &["--summary", "--llm"],
        &["day", "date", "days"],
        &["summary", "tokens", "llm"],
    )
    .unwrap();
    assert!(llm_opts.has("summary") && llm_opts.has("llm"));
    let init_opts = Opts::parse(
        &["--template", "sprites"],
        &["out", "name", "author", "template"],
        &["force"],
    )
    .unwrap();
    assert_eq!(init_opts.get("template"), Some("sprites"));
}
