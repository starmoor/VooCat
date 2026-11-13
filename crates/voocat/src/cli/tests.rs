//! 命令行子命令解析、选项校验与退出码约定单元测试。

use super::*;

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
        assert_eq!(dispatch(&["status".into()]).unwrap(), 4);
        assert_eq!(dispatch(&["--json".into(), "status".into()]).unwrap(), 4);
        assert_eq!(
            dispatch(&["sim-windows".into(), "--windows".into(), "[]".into()]).unwrap(),
            4
        );
        assert_eq!(
            dispatch(&[
                "--json".into(),
                "sim-windows".into(),
                "--windows".into(),
                "[]".into()
            ])
            .unwrap(),
            4
        );
        assert_eq!(
            dispatch(&["sim-windows".into(), "--clear".into(), "--json".into()]).unwrap(),
            4
        );
        assert_eq!(dispatch(&["dump-terrain".into()]).unwrap(), 4);
        assert_eq!(
            dispatch(&[
                "dump-terrain".into(),
                "--out".into(),
                "-".into(),
                "--json".into()
            ])
            .unwrap(),
            4
        );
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
        &["usage", "--nope"],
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
        // mod 的子命令选实例只用 --id，与 status、mod list 一致。--instance 是提醒那边的叫法。
        &["mod", "import", "x.zip", "--instance", "cat-2"],
        &["mod", "disable", "x", "--instance", "cat-2"],
        &["mod", "enable", "x", "--instance", "cat-2"],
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
}

fn collect_non_test_rs(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if path.is_dir() {
            if name != "tests" {
                collect_non_test_rs(&path, out);
            }
        } else if name.ends_with(".rs") && name != "tests.rs" && !name.ends_with("_tests.rs") {
            out.push(path);
        }
    }
}

/// 去掉 Rust `//` 行注释与内联 `#[cfg(test)] mod tests { ... }` 尾部，避免静态扫描误命中注释或测试样例。
fn strip_comments_and_inline_tests(src: &str) -> String {
    let mut out = String::with_capacity(src.len());
    for line in src.lines() {
        if line.trim_start().starts_with("#[cfg(test)]") && line.contains("mod ") {
            break;
        }
        let bytes = line.as_bytes();
        let mut i = 0;
        let mut in_str = false;
        while i < bytes.len() {
            let b = bytes[i];
            if in_str {
                if b == b'\\' && i + 1 < bytes.len() {
                    i += 2;
                    continue;
                }
                if b == b'"' {
                    in_str = false;
                }
            } else if b == b'"' {
                in_str = true;
            } else if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
                break;
            }
            i += 1;
        }
        if line.trim() == "#[cfg(test)]" {
            out.push_str("#[cfg(test)]\n");
            continue;
        }
        out.push_str(&line[..i]);
        out.push('\n');
    }
    if let Some(pos) = out.find("#[cfg(test)]\nmod ") {
        out.truncate(pos);
    }
    out
}

fn extract_quoted_literals(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'"' {
            i += 1;
            let start = i;
            while i < bytes.len() {
                if bytes[i] == b'\\' && i + 1 < bytes.len() {
                    i += 2;
                    continue;
                }
                if bytes[i] == b'"' {
                    out.push(s[start..i].to_string());
                    i += 1;
                    break;
                }
                i += 1;
            }
        } else {
            i += 1;
        }
    }
    out
}

fn split_top_level_args(inner: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let bytes = inner.as_bytes();
    let mut depth = 0usize;
    let mut in_str = false;
    let mut start = 0;
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if in_str {
            if b == b'\\' && i + 1 < bytes.len() {
                i += 2;
                continue;
            }
            if b == b'"' {
                in_str = false;
            }
        } else {
            match b {
                b'"' => in_str = true,
                b'(' | b'[' | b'{' => depth += 1,
                b')' | b']' | b'}' => depth = depth.saturating_sub(1),
                b',' if depth == 0 => {
                    parts.push(inner[start..i].trim());
                    start = i + 1;
                }
                _ => {}
            }
        }
        i += 1;
    }
    let tail = inner[start..].trim();
    if !tail.is_empty() {
        parts.push(tail);
    }
    parts
}

fn parse_match_cmd_arms(src: &str) -> std::collections::BTreeSet<String> {
    let mut cmds = std::collections::BTreeSet::new();
    let start = src
        .find("match cmd {")
        .expect("parse.rs 中未找到 match cmd");
    let mut depth = 0i32;
    for line in src[start..].lines() {
        let trimmed = line.trim();
        let before = depth;
        for ch in trimmed.chars() {
            match ch {
                '{' => depth += 1,
                '}' => depth -= 1,
                _ => {}
            }
        }
        if before == 1
            && let Some(rest) = trimmed.strip_prefix('"')
            && let Some((name, after)) = rest.split_once('"')
            && after.trim_start().starts_with("=>")
        {
            cmds.insert(name.to_string());
        }
        if depth == 0 && before > 0 {
            break;
        }
    }
    cmds
}

#[test]
fn no_subcommand_declares_global_json_option() {
    assert!(!RUN_VALUES.contains(&"json"));
    assert!(!RUN_FLAGS.contains(&"json"));
    let src_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    collect_non_test_rs(&src_dir, &mut files);
    let mut checked = 0usize;
    for path in files {
        let raw = std::fs::read_to_string(&path).unwrap();
        let clean = strip_comments_and_inline_tests(&raw);
        let mut cursor = 0;
        while let Some(rel) = clean[cursor..].find("Opts::parse(") {
            let open = cursor + rel + "Opts::parse(".len();
            let bytes = clean.as_bytes();
            let mut depth = 1usize;
            let mut in_str = false;
            let mut i = open;
            while i < bytes.len() && depth > 0 {
                let b = bytes[i];
                if in_str {
                    if b == b'\\' && i + 1 < bytes.len() {
                        i += 2;
                        continue;
                    }
                    if b == b'"' {
                        in_str = false;
                    }
                } else {
                    match b {
                        b'"' => in_str = true,
                        b'(' => depth += 1,
                        b')' => depth -= 1,
                        _ => {}
                    }
                }
                i += 1;
            }
            let inner = &clean[open..i.saturating_sub(1)];
            let args = split_top_level_args(inner);
            assert!(args.len() == 3, "{}: Opts::parse({inner})", path.display());
            for slot in &args[1..=2] {
                assert!(
                    !extract_quoted_literals(slot).iter().any(|s| s == "json"),
                    "{} 在 Opts::parse 中声明了与全局冲突的 --json",
                    path.display()
                );
            }
            checked += 1;
            cursor = i;
        }
    }
    assert!(
        checked >= 30,
        "预期至少扫描 30 处 Opts::parse，实际 {checked}"
    );
}

#[test]
fn usage_and_dispatch_subcommands_stay_in_sync() {
    use std::collections::BTreeSet;
    let is_cmd_word =
        |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_lowercase() || b == b'-');
    let mut usage_cmds = BTreeSet::new();
    let mut in_section = false;
    for line in USAGE.lines() {
        if line == "命令:" {
            in_section = true;
            continue;
        }
        if !in_section {
            continue;
        }
        if line.trim().is_empty() {
            break;
        }
        let Some(rest) = line.strip_prefix("  ") else {
            continue;
        };
        if rest.starts_with(' ') {
            continue;
        }
        let col = rest.split("  ").next().unwrap_or(rest).trim();
        let mut parts = col.split_whitespace();
        let Some(first) = parts.next() else {
            continue;
        };
        match parts.next() {
            Some(sub) if is_cmd_word(sub) => {
                usage_cmds.insert(format!("{first} {sub}"));
            }
            _ => {
                usage_cmds.insert(first.to_string());
            }
        }
    }

    let cli_src = include_str!("../cli.rs");
    let start = cli_src.find("match rest.first().copied() {").unwrap();
    let body = &cli_src[start..];
    let mut dispatch_cmds = BTreeSet::new();
    let mut nested_parents = BTreeSet::new();
    let mut depth = 0i32;
    let mut current_parent: Option<String> = None;
    let aliases = ["-h", "--help", "--version"];
    for line in body.lines() {
        let trimmed = line.trim();
        let before = depth;
        for ch in trimmed.chars() {
            match ch {
                '{' => depth += 1,
                '}' => depth -= 1,
                _ => {}
            }
        }
        if before == 1 {
            current_parent = None;
            if let Some((head, tail)) = trimmed.split_once("=>") {
                if head.contains("tail.first() == Some(&\"") {
                    let parent = extract_quoted_literals(head.split(" if ").next().unwrap())
                        .into_iter()
                        .next()
                        .unwrap();
                    let sub = extract_quoted_literals(head.split(" if ").nth(1).unwrap())
                        .into_iter()
                        .next()
                        .unwrap();
                    nested_parents.insert(parent.clone());
                    dispatch_cmds.insert(format!("{parent} {sub}"));
                } else {
                    for lit in extract_quoted_literals(head) {
                        if aliases.contains(&lit.as_str()) {
                            continue;
                        }
                        if tail.trim_start().starts_with("match tail.first()") {
                            nested_parents.insert(lit.clone());
                            current_parent = Some(lit);
                        } else if !nested_parents.contains(&lit) {
                            dispatch_cmds.insert(lit);
                        }
                    }
                }
            }
        } else if before == 2
            && let Some(parent) = &current_parent
            && let Some((head, _)) = trimmed.split_once("=>")
        {
            for sub in extract_quoted_literals(head) {
                dispatch_cmds.insert(format!("{parent} {sub}"));
            }
        }
        if depth == 0 && before > 0 {
            break;
        }
    }
    assert_eq!(usage_cmds, dispatch_cmds);
}

#[test]
fn every_emitted_control_cmd_is_parsed_by_runtime() {
    use std::collections::BTreeSet;
    let parse_src = include_str!("../runtime/control/parse.rs");
    let parsed = parse_match_cmd_arms(parse_src);
    assert!(parsed.contains("status") && parsed.contains("sim-windows"));

    let src_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    collect_non_test_rs(&src_dir, &mut files);
    let mut emitted = BTreeSet::new();
    for path in files {
        let raw = std::fs::read_to_string(&path).unwrap();
        let clean = strip_comments_and_inline_tests(&raw);
        let mut cursor = 0;
        while let Some(rel) = clean[cursor..].find("\"cmd\"") {
            let after = clean[cursor + rel + 5..].trim_start();
            if let Some(after_colon) = after.strip_prefix(':') {
                let val = after_colon.trim_start();
                if let Some(rest) = val.strip_prefix('"')
                    && let Some((name, _)) = rest.split_once('"')
                {
                    emitted.insert(name.to_string());
                }
            }
            cursor += rel + 5;
        }
        let mut cursor = 0;
        while let Some(rel) = clean[cursor..].find("notify_reload(") {
            let open = cursor + rel + "notify_reload(".len();
            if let Some(close) = clean[open..].find(')') {
                let args = split_top_level_args(&clean[open..open + close]);
                if args.len() == 2
                    && let Some(lit) = extract_quoted_literals(args[1]).into_iter().next()
                {
                    emitted.insert(lit);
                }
            }
            cursor = open;
        }
    }
    assert!(!emitted.is_empty());
    let missing: Vec<_> = emitted.difference(&parsed).cloned().collect();
    assert!(
        missing.is_empty(),
        "命令发送端包含 parse.rs 未处理的 cmd：{missing:?}"
    );
}
