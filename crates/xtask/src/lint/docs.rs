//! 文档引用完整性校验：检查 Markdown 行内反引号中的路径、花括号展开与 `.rs::symbol` 符号存在性。

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

use super::scan::{contains_ident, is_ident_byte};
use crate::to_slash;

const ROOT_DOCS: &[&str] = &["README.md", "AGENTS.md", "ARCHITECTURE.md"];
const ROOT_PREFIXES: &[&str] = &["crates/", "docs/", "scripts/", "examples/"];

pub(super) fn check_doc_refs(root: &Path, crates_rs: &[PathBuf], problems: &mut Vec<String>) {
    let mut doc_files: Vec<PathBuf> = ROOT_DOCS
        .iter()
        .map(|name| root.join(name))
        .filter(|p| p.is_file())
        .collect();
    if let Ok(read) = fs::read_dir(root.join("docs")) {
        for item in read.flatten() {
            let p = item.path();
            if p.extension().and_then(|e| e.to_str()) == Some("md")
                && p.file_name().and_then(|n| n.to_str()) != Some("FILE_INDEX.md")
            {
                doc_files.push(p);
            }
        }
    }
    doc_files.sort();

    let mut crate_names = BTreeSet::new();
    if let Ok(read) = fs::read_dir(root.join("crates")) {
        for item in read.flatten() {
            if item.file_type().is_ok_and(|t| t.is_dir())
                && let Some(n) = item.file_name().to_str()
            {
                crate_names.insert(n.to_string());
            }
        }
    }
    let rel_rs: Vec<String> = crates_rs
        .iter()
        .map(|p| to_slash(p.strip_prefix(root).unwrap_or(p)))
        .collect();

    let mut ctx = DocCtx {
        root,
        crate_names,
        rel_rs,
        cache: BTreeMap::new(),
        problems,
    };

    for doc in doc_files {
        let Ok(content) = fs::read_to_string(&doc) else {
            ctx.problems.push(format!("{}: 读取失败", to_slash(&doc)));
            continue;
        };
        let doc_rel = to_slash(doc.strip_prefix(root).unwrap_or(&doc));
        let mut in_fence = false;
        for (idx, raw) in content.lines().enumerate() {
            if raw.trim_start().starts_with("```") {
                in_fence = !in_fence;
                continue;
            }
            if in_fence {
                continue;
            }
            for span in inline_backtick_spans(raw) {
                ctx.verify_span(&doc_rel, idx + 1, span.trim());
            }
        }
    }
}

struct DocCtx<'a> {
    root: &'a Path,
    crate_names: BTreeSet<String>,
    rel_rs: Vec<String>,
    cache: BTreeMap<String, String>,
    problems: &'a mut Vec<String>,
}

impl DocCtx<'_> {
    fn verify_span(&mut self, doc_rel: &str, line_no: usize, span: &str) {
        if span.contains('*') || span.contains('<') || span.contains("...") || span.contains('…')
        {
            return;
        }
        let has_root_prefix = ROOT_PREFIXES.iter().any(|p| span.starts_with(p));
        let has_crate_src = span
            .split_once("/src/")
            .is_some_and(|(head, _)| self.crate_names.contains(head));

        if has_root_prefix || has_crate_src {
            let head = if span.starts_with("scripts/") {
                span.split_whitespace().next().unwrap_or(span)
            } else {
                if span.contains(char::is_whitespace) {
                    return;
                }
                span
            };
            let head = head.trim_end_matches([':', ')', '(', '，', '。']);
            let full = if has_crate_src {
                format!("crates/{head}")
            } else {
                head.to_string()
            };
            if let Some((file_part, sym_part)) = full.split_once(".rs::") {
                let file_rel = format!("{file_part}.rs");
                self.check_symbol(doc_rel, line_no, span, &[file_rel], sym_part);
            } else {
                for candidate in expand_braces(&full) {
                    if !self.root.join(&candidate).exists() {
                        self.problems.push(format!(
                            "{doc_rel}:{line_no}: 引用路径不存在 `{candidate}`（源自 `{span}`）"
                        ));
                    }
                }
            }
            return;
        }
        if span.contains(char::is_whitespace) {
            return;
        }
        if let Some((file_part, sym_part)) = span.split_once(".rs::") {
            let suffix = format!("{file_part}.rs");
            let matches = match_rs_suffix(&self.rel_rs, &suffix);
            if matches.is_empty() {
                self.problems
                    .push(format!("{doc_rel}:{line_no}: 引用文件不存在 `{span}`"));
            } else {
                self.check_symbol(doc_rel, line_no, span, &matches, sym_part);
            }
            return;
        }
        if span.contains('{') && span.contains('}') && span.ends_with(".rs") {
            for candidate in expand_braces(span) {
                if match_rs_suffix(&self.rel_rs, &candidate).is_empty() {
                    self.problems.push(format!(
                        "{doc_rel}:{line_no}: 展开路径不存在 `{candidate}`（源自 `{span}`）"
                    ));
                }
            }
        }
    }

    fn check_symbol(
        &mut self,
        doc_rel: &str,
        line_no: usize,
        span: &str,
        files: &[String],
        sym_part: &str,
    ) {
        let leaf = sym_part
            .trim_end_matches("()")
            .rsplit("::")
            .next()
            .unwrap_or("")
            .trim();
        if leaf.is_empty() || !leaf.bytes().all(is_ident_byte) {
            return;
        }
        let mut any_exists = false;
        for rel in files {
            let abs = self.root.join(rel);
            if !abs.is_file() {
                continue;
            }
            any_exists = true;
            let text = self
                .cache
                .entry(rel.clone())
                .or_insert_with(|| fs::read_to_string(&abs).unwrap_or_default());
            if contains_ident(text, leaf) {
                return;
            }
        }
        if !any_exists {
            self.problems
                .push(format!("{doc_rel}:{line_no}: 引用文件不存在 `{span}`"));
        } else {
            self.problems.push(format!(
                "{doc_rel}:{line_no}: 未在 `{}` 中找到符号 `{leaf}`（源自 `{span}`）",
                files.join(" / ")
            ));
        }
    }
}

fn inline_backtick_spans(line: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = line;
    while let Some(open) = rest.find('`') {
        let after = &rest[open + 1..];
        let Some(close) = after.find('`') else {
            break;
        };
        let span = &after[..close];
        if !span.is_empty() {
            out.push(span);
        }
        rest = &after[close + 1..];
    }
    out
}

fn match_rs_suffix(rel_rs: &[String], suffix: &str) -> Vec<String> {
    let needle = format!("/{suffix}");
    rel_rs
        .iter()
        .filter(|p| p.as_str() == suffix || p.ends_with(&needle))
        .cloned()
        .collect()
}

pub(super) fn expand_braces(pattern: &str) -> Vec<String> {
    let Some(open) = pattern.find('{') else {
        return vec![pattern.to_string()];
    };
    let Some(rel_close) = pattern[open + 1..].find('}') else {
        return vec![pattern.to_string()];
    };
    let close = open + 1 + rel_close;
    let prefix = &pattern[..open];
    let suffix = &pattern[close + 1..];
    pattern[open + 1..close]
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|item| format!("{prefix}{item}{suffix}"))
        .collect()
}
