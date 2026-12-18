//! 仓库工具：生成并校验 `docs/FILE_INDEX.md` 索引、执行架构红线静态校验与渲染视觉回归快照对比。
//! 每个源文件首行必须是完整的一句话 `//! 职责描述`，索引从首行汇总生成。用法：`cargo run -p xtask -- <index [--check] | lint | snapshots [--update]>`。
//! 子模块导航：文件索引生成与校验 `index`、架构红线与文档引用校验 `lint`、资源摘要与 Markdown 索引渲染 `render`、渲染视觉回归快照 `snapshots`。

use std::{
    env, fs, io,
    path::{Path, PathBuf},
};

/// 额外纳入索引的内置资源与样例目录：`(相对路径, 是否必选)`。
const EXTRA_DIRS: &[(&str, bool)] = &[("crates/voocat/builtin", true), ("examples", false)];

#[derive(Debug, PartialEq, Eq)]
struct Entry {
    krate: String,
    /// 相对 `crates/<crate>/src/` 的路径，使用 `/`。
    rel_src: String,
    /// 相对仓库根的路径，用于告警输出。
    full_path: String,
    doc: String,
    lines: usize,
}

#[derive(Debug, PartialEq, Eq)]
struct AssetEntry {
    path: String,
    doc: String,
    lines: usize,
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let code = match args.first().map(String::as_str) {
        Some("index") => index_command(&args[1..]),
        Some("lint") => lint::run(&args[1..]),
        Some("snapshots") => snapshots::run(&args[1..]),
        _ => usage_error(),
    };
    std::process::exit(code);
}

fn usage_error() -> i32 {
    eprintln!("usage: cargo run -p xtask -- <index [--check] | lint | snapshots [--update]>");
    2
}

fn repo_root() -> PathBuf {
    let manifest = env::var("CARGO_MANIFEST_DIR").expect("run through cargo");
    PathBuf::from(manifest)
        .parent()
        .and_then(Path::parent)
        .map(Path::to_path_buf)
        .expect("xtask lives at crates/xtask")
}

fn strip_bom(line: &str, line_idx: usize) -> &str {
    if line_idx == 0 {
        line.trim_start_matches('\u{feff}')
    } else {
        line
    }
}

fn to_slash(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// 递归收集指定扩展名的普通文件；不跟随符号链接（防循环与越界读），非预期的 I/O 错误记入 `problems`。
fn collect_by_ext(
    dir: &Path,
    root: &Path,
    exts: &[&str],
    required: bool,
    out: &mut Vec<PathBuf>,
    problems: &mut Vec<String>,
) {
    let rel_dir = to_slash(dir.strip_prefix(root).unwrap_or(dir));
    let read = match fs::read_dir(dir) {
        Ok(r) => r,
        Err(e) if !required && e.kind() == io::ErrorKind::NotFound => return,
        Err(e) => {
            problems.push(format!("{rel_dir}: 读取目录失败：{e}"));
            return;
        }
    };
    for item in read {
        let e = match item {
            Ok(e) => e,
            Err(err) => {
                problems.push(format!("{rel_dir}: 读取目录项失败：{err}"));
                continue;
            }
        };
        let p = e.path();
        if e.file_name().to_str().is_some_and(|n| n.starts_with('.')) {
            continue;
        }
        let ft = match e.file_type() {
            Ok(ft) => ft,
            Err(err) => {
                let rel = to_slash(p.strip_prefix(root).unwrap_or(&p));
                problems.push(format!("{rel}: 读取文件类型失败：{err}"));
                continue;
            }
        };
        if ft.is_symlink() {
            continue;
        }
        if ft.is_dir() {
            collect_by_ext(&p, root, exts, true, out, problems);
        } else if ft.is_file()
            && p.extension()
                .and_then(|x| x.to_str())
                .is_some_and(|x| exts.contains(&x))
        {
            out.push(p);
        }
    }
}

mod index;
mod lint;
mod render;
mod snapshots;
use index::{code_span, escape_cell, index_command};
#[cfg(test)]
use index::{module_sort_key, parse_index_args, splice_index, validate_doc_line};
#[cfg(test)]
use render::summarize_asset;
use render::{collect_assets, render_index};

#[cfg(test)]
mod tests;
