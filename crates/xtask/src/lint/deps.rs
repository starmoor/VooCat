//! Cargo.toml 依赖节解析、零外部依赖红线与 voocat 禁用 tiny-skia 校验。

use std::{fs, path::Path};

use super::super::strip_bom;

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

pub(super) fn check_zero_deps(root: &Path, rel: &str, problems: &mut Vec<String>) {
    let Ok(content) = fs::read_to_string(root.join(rel)) else {
        problems.push(format!("{rel}: 读取失败"));
        return;
    };
    for (line, dep) in parse_dep_entries(&content, false) {
        problems.push(format!("{rel}:{line}: 违反零外部依赖红线，发现 `{dep}`"));
    }
}

pub(super) fn check_voocat_no_tiny_skia(root: &Path, problems: &mut Vec<String>) {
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
