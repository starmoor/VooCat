//! 仓库工具：生成并校验 docs/FILE_INDEX.md 的文件索引，并检查首行职责完整性与超长文件提醒。
//! 每个源文件首行必须是完整的一句话 `//! 职责描述`，索引从首行汇总生成，避免与代码漂移。用法：`cargo run -p xtask -- index [--check]`。

use std::{
    env, fs,
    path::{Path, PathBuf},
};

const START: &str = "<!-- index:start -->";
const END: &str = "<!-- index:end -->";
/// `AGENTS.md` 约定的单文件建议上限；超出时只做提醒，不阻断已有历史文件的校验。
const MAX_RECOMMENDED_LINES: usize = 700;

#[derive(Debug)]
struct Entry {
    path: String,
    doc: String,
    lines: usize,
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let code = match args.first().map(String::as_str) {
        Some("index") => index_command(&args[1..]),
        _ => {
            eprintln!("usage: cargo run -p xtask -- index [--check]");
            2
        }
    };
    std::process::exit(code);
}

fn repo_root() -> PathBuf {
    let manifest = env::var("CARGO_MANIFEST_DIR").expect("run through cargo");
    PathBuf::from(manifest)
        .parent()
        .and_then(Path::parent)
        .map(Path::to_path_buf)
        .expect("xtask lives at crates/xtask")
}

fn validate_doc_line(doc: &str) -> Option<&'static str> {
    if doc.is_empty() {
        return Some("首行 `//!` 后没有职责描述");
    }
    if doc.ends_with(['，', ',', '：', ':', '、', '（', '(']) {
        return Some("首行 `//!` 以未完结标点结尾，请写成完整的一句话");
    }
    None
}

fn escape_cell(doc: &str) -> String {
    doc.replace('|', r"\|")
}

fn warn_oversized(entries: &[Entry]) {
    let mut big: Vec<&Entry> = entries
        .iter()
        .filter(|e| e.lines > MAX_RECOMMENDED_LINES)
        .collect();
    if big.is_empty() {
        return;
    }
    big.sort_by(|a, b| b.lines.cmp(&a.lines).then_with(|| a.path.cmp(&b.path)));
    eprintln!(
        "index: 提示——有 {} 个文件超过 {MAX_RECOMMENDED_LINES} 行建议上限（不阻断校验，新增逻辑请优先拆分）：",
        big.len()
    );
    for e in big {
        eprintln!("  - {} ({} 行)", e.path, e.lines);
    }
}

fn index_command(args: &[String]) -> i32 {
    let check = args.iter().any(|a| a == "--check");
    let root = repo_root();
    let mut entries = Vec::new();
    let mut problems = Vec::new();

    let mut crates: Vec<PathBuf> = fs::read_dir(root.join("crates"))
        .expect("crates/ exists")
        .map(|e| e.expect("readable dir entry").path())
        .filter(|p| p.is_dir())
        .collect();
    crates.sort();

    for krate in crates {
        let mut files = Vec::new();
        collect_rs(&krate.join("src"), &mut files);
        files.sort();
        for file in files {
            let rel = file
                .strip_prefix(&root)
                .unwrap_or(&file)
                .to_string_lossy()
                .replace('\\', "/");
            let text = match fs::read_to_string(&file) {
                Ok(text) => text,
                // 读不了或不是 UTF-8 时别伪装成“首行不对”，把真正的原因报出来。
                Err(e) => {
                    problems.push(format!("{rel}: 读不了：{e}"));
                    continue;
                }
            };
            let lines = text.lines().count();
            let first = text.lines().next().unwrap_or("");
            if let Some(doc) = first.strip_prefix("//!") {
                let doc = doc.trim();
                if let Some(reason) = validate_doc_line(doc) {
                    problems.push(format!("{rel}: {reason}"));
                }
                entries.push(Entry {
                    path: rel,
                    doc: escape_cell(doc),
                    lines,
                });
            } else {
                problems.push(format!("{rel}: 首行不是 `//! 职责描述`"));
            }
        }
    }

    for p in &problems {
        eprintln!("index: {p}");
    }
    if !problems.is_empty() {
        return 1;
    }

    let mut table = String::new();
    table.push_str("| 文件 | 职责 | 行数 |\n|---|---|---|\n");
    let mut current_crate = String::new();
    for e in &entries {
        let krate = e.path.split('/').nth(1).unwrap_or("").to_string();
        if krate != current_crate {
            table.push_str(&format!("| **{krate}** | | |\n"));
            current_crate = krate;
        }
        table.push_str(&format!("| {} | {} | {} |\n", e.path, e.doc, e.lines));
    }

    let index_path = root.join("docs/FILE_INDEX.md");
    let existing = fs::read_to_string(&index_path).unwrap_or_default();
    let (before, rest) = match existing.find(START) {
        Some(i) => (&existing[..i], &existing[i..]),
        None => {
            eprintln!("index: docs/FILE_INDEX.md 缺少 {START}");
            return 1;
        }
    };
    let after = match rest.find(END) {
        Some(i) => &rest[i + END.len()..],
        None => {
            eprintln!("index: docs/FILE_INDEX.md 缺少 {END}");
            return 1;
        }
    };
    let rendered = format!("{before}{START}\n{table}{END}{after}");
    if rendered == existing {
        println!(
            "index: docs/FILE_INDEX.md 已是最新，{} 个文件",
            entries.len()
        );
        warn_oversized(&entries);
        return 0;
    }
    if check {
        eprintln!(
            "index: docs/FILE_INDEX.md 的文件索引过期，跑 `cargo run -p xtask -- index` 更新"
        );
        return 1;
    }
    if let Err(e) = fs::write(&index_path, rendered) {
        eprintln!("index: 写入 docs/FILE_INDEX.md 失败：{e}");
        return 1;
    }
    println!("index: 已更新，{} 个文件", entries.len());
    warn_oversized(&entries);
    0
}

fn collect_rs(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(read) = fs::read_dir(dir) else {
        return;
    };
    for e in read.flatten() {
        let p = e.path();
        if p.is_dir() {
            collect_rs(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_first_line_completeness() {
        assert!(validate_doc_line("").is_some());
        assert!(validate_doc_line("2D 骨骼系统：").is_some());
        assert!(validate_doc_line("展示饥饿、口渴、").is_some());
        assert!(validate_doc_line("坐标是 192×192，").is_some());
        assert!(validate_doc_line("2D 骨骼系统与弹簧混合器。").is_none());
        assert!(validate_doc_line("`voocat` 表（纯数据）").is_none());
    }

    #[test]
    fn escapes_markdown_pipes() {
        assert_eq!(escape_cell("a|b|c"), r"a\|b\|c");
    }
}
