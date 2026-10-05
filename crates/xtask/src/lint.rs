//! 架构红线与文档引用静态校验：检查零外部依赖、内核纯度、分层方向、文档路径、子模块导航与路线图状态词。
//! 子模块导航：文档路径与符号校验 `docs`、Rust 词法去注释与测试段裁剪 `scan`。

use std::{
    fs,
    path::{Path, PathBuf},
};

use super::{collect_by_ext, repo_root, strip_bom, to_slash, usage_error};

mod docs;
mod scan;
#[cfg(test)]
mod tests;

use scan::{
    contains_ident, contains_token_left_bound, extract_crate_refs, is_cfg_test_attr, is_ident_byte,
    non_test_code_lines,
};

/// `whisker-core` 底层模块：非测试代码不得引用 `crate::behavior` 或 `crate::world`。
const CORE_LOWER_MODULES: &[&str] = &[
    "anim", "apps", "effect", "gaze", "geom", "logging", "mind", "paths", "perceive", "pose",
    "rig", "stats", "terrain", "time", "usage",
];

/// `whisker-core` 允许触碰 OS API 的唯一三个文件。
const CORE_OS_ALLOWLIST: &[&str] = &["logging.rs", "paths.rs", "time.rs"];

/// `whisker-core` 非测试代码禁止出现的 OS/阻塞/时钟符号前缀。
const FORBIDDEN_OS_TOKENS: &[&str] = &[
    "std::fs",
    "std::time",
    "std::net",
    "std::process",
    "std::env",
    "std::thread",
    "Instant::",
    "SystemTime::",
];

const ROADMAP_STATUSES: &[&str] = &["未开始", "进行中", "完成", "已复审"];
const CHECK_COUNT: usize = 7;

pub(super) fn run(args: &[String]) -> i32 {
    if !args.is_empty() {
        return usage_error();
    }
    let root = repo_root();
    let problems = check_repo(&root);
    if problems.is_empty() {
        println!("lint: 通过（{CHECK_COUNT} 项检查无异常）");
        return 0;
    }
    for p in &problems {
        eprintln!("lint: {p}");
    }
    eprintln!("lint: 失败，共 {} 处问题", problems.len());
    1
}

/// 对仓库根目录执行全部 7 项静态红线校验，返回可读问题列表。
pub(super) fn check_repo(root: &Path) -> Vec<String> {
    let mut problems = Vec::new();
    let mut crates_rs = Vec::new();
    collect_by_ext(
        &root.join("crates"),
        root,
        &["rs"],
        true,
        &mut crates_rs,
        &mut problems,
    );
    crates_rs.sort();

    check_zero_deps(root, "crates/whisker-core/Cargo.toml", &mut problems);
    check_zero_deps(root, "crates/xtask/Cargo.toml", &mut problems);
    check_voocat_no_tiny_skia(root, &mut problems);
    check_core_no_os(root, &crates_rs, &mut problems);
    check_core_layering(root, &crates_rs, &mut problems);
    docs::check_doc_refs(root, &crates_rs, &mut problems);
    check_module_nav(root, &crates_rs, &mut problems);
    check_roadmap_status(root, &mut problems);
    problems
}

/// 解析 TOML 依赖节中的包名（含 `[dependencies.foo]` 与 `[target.*.dependencies]` 形式）。
fn parse_dep_entries(content: &str, include_dev: bool) -> Vec<(usize, String)> {
    let mut in_dep = false;
    let mut out = Vec::new();
    for (idx, raw) in content.lines().enumerate() {
        let line = strip_toml_comment(strip_bom(raw, idx)).trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            let sec = line.trim_matches(|c| c == '[' || c == ']').trim();
            if let Some(sub) = dotted_dep_table(sec, include_dev) {
                out.push((idx + 1, sub.to_string()));
                in_dep = false;
            } else {
                in_dep = is_dep_section(sec, include_dev);
            }
            continue;
        }
        if in_dep && let Some((lhs, _)) = line.split_once('=') {
            let key = lhs.trim().trim_matches(['"', '\'']);
            let base = key.split('.').next().unwrap_or(key).trim();
            if !base.is_empty() {
                out.push((idx + 1, base.to_string()));
            }
        }
    }
    out
}

fn is_dep_section(sec: &str, include_dev: bool) -> bool {
    if sec == "dependencies" || (sec.starts_with("target.") && sec.ends_with(".dependencies")) {
        return true;
    }
    include_dev
        && (matches!(sec, "dev-dependencies" | "build-dependencies")
            || (sec.starts_with("target.")
                && (sec.ends_with(".dev-dependencies") || sec.ends_with(".build-dependencies"))))
}

fn dotted_dep_table(sec: &str, include_dev: bool) -> Option<&str> {
    let suffixes: &[&str] = if include_dev {
        &["dependencies.", "dev-dependencies.", "build-dependencies."]
    } else {
        &["dependencies."]
    };
    for sfx in suffixes {
        if let Some(rest) = sec.strip_prefix(sfx) {
            return rest.split('.').next().filter(|s| !s.is_empty());
        }
        let mid = format!(".{sfx}");
        if sec.starts_with("target.")
            && let Some((_, rest)) = sec.rsplit_once(&mid)
        {
            return rest.split('.').next().filter(|s| !s.is_empty());
        }
    }
    None
}

fn strip_toml_comment(line: &str) -> &str {
    let (mut in_single, mut in_double, mut escaped) = (false, false, false);
    for (i, ch) in line.char_indices() {
        if in_double {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_double = false;
            }
        } else if in_single {
            in_single = ch != '\'';
        } else {
            match ch {
                '"' => in_double = true,
                '\'' => in_single = true,
                '#' => return &line[..i],
                _ => {}
            }
        }
    }
    line
}

fn check_zero_deps(root: &Path, rel: &str, problems: &mut Vec<String>) {
    let Ok(content) = fs::read_to_string(root.join(rel)) else {
        problems.push(format!("{rel}: 读取失败"));
        return;
    };
    for (line, dep) in parse_dep_entries(&content, false) {
        problems.push(format!("{rel}:{line}: 违反零外部依赖红线，发现 `{dep}`"));
    }
}

fn check_voocat_no_tiny_skia(root: &Path, problems: &mut Vec<String>) {
    let rel = "crates/voocat/Cargo.toml";
    let Ok(content) = fs::read_to_string(root.join(rel)) else {
        problems.push(format!("{rel}: 读取失败"));
        return;
    };
    for (line, dep) in parse_dep_entries(&content, true) {
        if dep == "tiny-skia" || dep == "tiny_skia" {
            problems.push(format!("{rel}:{line}: `voocat` 禁止直接依赖 `{dep}`"));
        }
    }
}

fn is_test_rs(rel: &str) -> bool {
    let path = Path::new(rel);
    if path.components().any(|c| c.as_os_str() == "tests") {
        return true;
    }
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n == "tests.rs" || n == "cases.rs" || n.ends_with("_tests.rs"))
}

fn check_core_no_os(root: &Path, crates_rs: &[PathBuf], problems: &mut Vec<String>) {
    let prefix = root.join("crates/whisker-core/src");
    for path in crates_rs {
        let Ok(rel_core) = path.strip_prefix(&prefix) else {
            continue;
        };
        let rel_core_s = to_slash(rel_core);
        if is_test_rs(&rel_core_s) || CORE_OS_ALLOWLIST.contains(&rel_core_s.as_str()) {
            continue;
        }
        let Ok(src) = fs::read_to_string(path) else {
            problems.push(format!("{}: 读取失败", to_slash(path)));
            continue;
        };
        let rel_repo = format!("crates/whisker-core/src/{rel_core_s}");
        for (line_no, line) in non_test_code_lines(&src) {
            for tok in FORBIDDEN_OS_TOKENS {
                if contains_token_left_bound(&line, tok) {
                    problems.push(format!("{rel_repo}:{line_no}: 内核非测试代码禁止 `{tok}`"));
                }
            }
        }
    }
}

fn check_core_layering(root: &Path, crates_rs: &[PathBuf], problems: &mut Vec<String>) {
    let prefix = root.join("crates/whisker-core/src");
    for path in crates_rs {
        let Ok(rel_core) = path.strip_prefix(&prefix) else {
            continue;
        };
        let rel_core_s = to_slash(rel_core);
        if is_test_rs(&rel_core_s) {
            continue;
        }
        let top = rel_core_s
            .split('/')
            .next()
            .unwrap_or("")
            .trim_end_matches(".rs");
        let is_lower = CORE_LOWER_MODULES.contains(&top);
        if !is_lower && top != "event" && top != "behavior" {
            continue;
        }
        let Ok(src) = fs::read_to_string(path) else {
            continue;
        };
        let rel_repo = format!("crates/whisker-core/src/{rel_core_s}");
        for (line_no, seg, snippet) in extract_crate_refs(&non_test_code_lines(&src)) {
            if is_lower && (seg == "behavior" || seg == "world") {
                problems.push(format!(
                    "{rel_repo}:{line_no}: 底层模块 `{top}` 禁止引用 `crate::{seg}`"
                ));
            } else if top == "event" {
                if seg == "world" {
                    problems.push(format!(
                        "{rel_repo}:{line_no}: `event` 禁止引用 `crate::world`"
                    ));
                } else if seg == "behavior" && !is_only_behavior_enum(&snippet) {
                    problems.push(format!(
                        "{rel_repo}:{line_no}: `event` 仅允许引用 `crate::behavior::Behavior`，发现 `{snippet}`"
                    ));
                }
            } else if top == "behavior" && (seg == "onboard" || seg == "world") {
                problems.push(format!(
                    "{rel_repo}:{line_no}: `behavior` 禁止引用 `crate::{seg}`"
                ));
            }
        }
    }
}

fn is_only_behavior_enum(snippet: &str) -> bool {
    let compact: String = snippet.chars().filter(|c| !c.is_whitespace()).collect();
    if let Some(rest) = compact.strip_prefix("behavior::Behavior") {
        rest.is_empty() || !is_ident_byte(rest.as_bytes()[0])
    } else {
        compact == "behavior::{Behavior}" || compact == "behavior::{Behavior,}"
    }
}

fn check_module_nav(root: &Path, crates_rs: &[PathBuf], problems: &mut Vec<String>) {
    for path in crates_rs {
        let rel = to_slash(path.strip_prefix(root).unwrap_or(path));
        if path.file_name().and_then(|n| n.to_str()) == Some("lib.rs") || is_test_rs(&rel) {
            continue;
        }
        let Ok(src) = fs::read_to_string(path) else {
            continue;
        };
        let mods = collect_non_test_mod_decls(&src);
        if mods.len() < 2 {
            continue;
        }
        let nav_lines: Vec<&str> = src
            .lines()
            .enumerate()
            .map(|(i, l)| strip_bom(l, i))
            .take_while(|l| l.starts_with("//!") || l.trim().is_empty())
            .filter(|l| l.starts_with("//!") && l.contains("导航"))
            .collect();
        if nav_lines.is_empty() {
            problems.push(format!(
                "{rel}: 声明了 {} 个非测试子模块，缺少 `//! 子模块导航`",
                mods.len()
            ));
            continue;
        }
        let nav_joined = nav_lines.join(" ");
        let missing: Vec<&str> = mods
            .iter()
            .map(String::as_str)
            .filter(|m| !contains_ident(&nav_joined, m))
            .collect();
        if !missing.is_empty() {
            problems.push(format!(
                "{rel}: `//! 子模块导航` 遗漏子模块：{}",
                missing.join("、")
            ));
        }
    }
}

fn collect_non_test_mod_decls(src: &str) -> Vec<String> {
    let cleaned = scan::strip_rust_comments(src);
    let mut mods = Vec::new();
    let mut prev_cfg_test = false;
    for raw in cleaned.lines() {
        let s = raw.trim();
        if is_cfg_test_attr(s) {
            prev_cfg_test = true;
            continue;
        }
        if s.is_empty() || s.starts_with("#[") {
            continue;
        }
        if let Some(name) = parse_mod_decl(s)
            && !prev_cfg_test
        {
            mods.push(name.to_string());
        }
        prev_cfg_test = false;
    }
    mods
}

fn parse_mod_decl(trimmed: &str) -> Option<&str> {
    let mut rest = trimmed;
    if let Some(after_pub) = rest.strip_prefix("pub") {
        let after_pub = after_pub.trim_start();
        if let Some(in_paren) = after_pub.strip_prefix('(') {
            let close = in_paren.find(')')?;
            rest = in_paren[close + 1..].trim_start();
        } else if trimmed
            .as_bytes()
            .get(3)
            .is_some_and(u8::is_ascii_whitespace)
        {
            rest = after_pub;
        }
    }
    let after_mod = rest
        .strip_prefix("mod")?
        .strip_prefix(char::is_whitespace)?;
    let name_part = after_mod.trim_start().strip_suffix(';')?.trim_end();
    (!name_part.is_empty() && name_part.bytes().all(is_ident_byte)).then_some(name_part)
}

fn check_roadmap_status(root: &Path, problems: &mut Vec<String>) {
    let rel = "docs/ROADMAP.md";
    let Ok(content) = fs::read_to_string(root.join(rel)) else {
        problems.push(format!("{rel}: 读取失败"));
        return;
    };
    let mut in_table = false;
    let mut found_table = false;
    for (idx, raw) in content.lines().enumerate() {
        let trimmed = raw.trim();
        if trimmed == "## 状态表" {
            in_table = true;
            found_table = true;
            continue;
        }
        if in_table && trimmed.starts_with("## ") {
            break;
        }
        if !in_table || !trimmed.starts_with('|') {
            continue;
        }
        let cols: Vec<&str> = trimmed.split('|').collect();
        if cols.len() < 4 {
            continue;
        }
        let status = cols[3].trim();
        if status == "状态" || status.chars().all(|c| matches!(c, '-' | ':' | ' ')) {
            continue;
        }
        if !ROADMAP_STATUSES.contains(&status) {
            problems.push(format!(
                "{rel}:{}: 状态词 `{status}` 不在白名单（仅允许 {}）",
                idx + 1,
                ROADMAP_STATUSES.join("/")
            ));
        }
    }
    if !found_table {
        problems.push(format!("{rel}: 缺少 `## 状态表` 章节"));
    }
}
