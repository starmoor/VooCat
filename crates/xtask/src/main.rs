//! 仓库工具：生成并校验 ARCHITECTURE.md 的文件索引。`cargo run -p xtask -- index [--check]`。
//! 每个源文件首行必须是 `//! 一句话职责`，索引就是从这些首行汇总来的，所以索引不会和代码漂移。

use std::{
    env, fs,
    path::{Path, PathBuf},
};

const START: &str = "<!-- index:start -->";
const END: &str = "<!-- index:end -->";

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
                if doc.is_empty() {
                    problems.push(format!("{rel}: 首行 `//!` 后没有职责描述"));
                }
                entries.push(Entry {
                    path: rel,
                    doc: doc.to_string(),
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

    let arch_path = root.join("ARCHITECTURE.md");
    let arch = fs::read_to_string(&arch_path).unwrap_or_default();
    let (before, rest) = match arch.find(START) {
        Some(i) => (&arch[..i], &arch[i..]),
        None => {
            eprintln!("index: ARCHITECTURE.md 缺少 {START}");
            return 1;
        }
    };
    let after = match rest.find(END) {
        Some(i) => &rest[i + END.len()..],
        None => {
            eprintln!("index: ARCHITECTURE.md 缺少 {END}");
            return 1;
        }
    };
    let rendered = format!("{before}{START}\n{table}{END}{after}");
    if rendered == arch {
        println!("index: ARCHITECTURE.md 已是最新，{} 个文件", entries.len());
        return 0;
    }
    if check {
        eprintln!("index: ARCHITECTURE.md 的文件索引过期，跑 `cargo run -p xtask -- index` 更新");
        return 1;
    }
    if let Err(e) = fs::write(&arch_path, rendered) {
        eprintln!("index: 写入 ARCHITECTURE.md 失败：{e}");
        return 1;
    }
    println!("index: 已更新，{} 个文件", entries.len());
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
