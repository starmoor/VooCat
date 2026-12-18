//! 命令行静态一致性检查单元测试：全局选项冲突、USAGE/dispatch 同步与控制命令覆盖率。
//! 子模块导航：源码扫描与语法切分辅助 scan。

mod scan;

use super::super::*;
use scan::{
    collect_non_test_rs, extract_quoted_literals, parse_match_cmd_arms, split_top_level_args,
    strip_comments_and_inline_tests,
};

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

    let cli_src = include_str!("../../cli.rs");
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
    let parse_src = include_str!("../../runtime/control/parse.rs");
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
