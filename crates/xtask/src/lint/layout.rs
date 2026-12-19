//! 静态校验：非测试源码子模块导航注释完整性与 `docs/ROADMAP.md` 状态词白名单检查。

use std::{
    fs,
    path::{Path, PathBuf},
};

use super::super::{strip_bom, to_slash};
use super::{
    ROADMAP_STATUSES, is_test_rs,
    scan::{self, contains_ident, is_cfg_test_attr, is_ident_byte},
};

pub(super) fn check_module_nav(root: &Path, crates_rs: &[PathBuf], problems: &mut Vec<String>) {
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

pub(super) fn check_roadmap_status(root: &Path, problems: &mut Vec<String>) {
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
