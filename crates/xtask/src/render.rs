//! `docs/FILE_INDEX.md` Markdown 索引渲染（内置资源采集与摘要提取见 `render/assets.rs`）。

mod assets;

use super::*;
pub(super) use assets::collect_assets;
#[cfg(test)]
pub(super) use assets::summarize_asset;

fn format_crate_entries(list: &[&Entry]) -> String {
    let mut roots: Vec<&str> = list
        .iter()
        .filter(|e| matches!(e.rel_src.as_str(), "lib.rs" | "main.rs"))
        .map(|e| e.rel_src.as_str())
        .collect();
    roots.sort_unstable();
    roots.dedup();
    if roots.is_empty() {
        "-".to_string()
    } else {
        roots
            .into_iter()
            .map(code_span)
            .collect::<Vec<_>>()
            .join(" / ")
    }
}

pub(super) fn render_index(entries: &[Entry], assets: &[AssetEntry]) -> String {
    let mut out = String::new();
    let mut groups: Vec<(&str, Vec<&Entry>, usize)> = Vec::new();
    for e in entries {
        if let Some(group) = groups.iter_mut().find(|(k, _, _)| *k == e.krate) {
            group.1.push(e);
            group.2 += e.lines;
        } else {
            groups.push((e.krate.as_str(), vec![e], e.lines));
        }
    }

    let mut sum_files = 0usize;
    let mut sum_lines = 0usize;
    out.push_str("## Crate 总览\n\n");
    out.push_str("| Crate | 源码目录 | 文件数 | 总行数 | 入口 |\n");
    out.push_str("|---|---|---:|---:|---|\n");
    for (krate, list, total_lines) in &groups {
        sum_files += list.len();
        sum_lines += *total_lines;
        out.push_str(&format!(
            "| {} | {} | {} | {} | {} |\n",
            code_span(krate),
            code_span(&format!("crates/{krate}/src/")),
            list.len(),
            total_lines,
            format_crate_entries(list)
        ));
    }
    out.push_str(&format!(
        "| **合计** | - | **{sum_files}** | **{sum_lines}** | - |\n"
    ));

    out.push_str("\n## 源码索引\n");
    for (krate, list, total_lines) in &groups {
        out.push_str(&format!(
            "\n### {krate}（{} 个文件，{} 行）\n\n",
            list.len(),
            total_lines
        ));
        out.push_str(&format!("> 路径前缀：`crates/{krate}/src/`\n\n"));
        out.push_str("| 文件 | 职责 | 行数 |\n|---|---|---:|\n");
        for e in list {
            out.push_str(&format!(
                "| {} | {} | {} |\n",
                code_span(&e.rel_src),
                e.doc,
                e.lines
            ));
        }
    }

    if !assets.is_empty() {
        let asset_lines: usize = assets.iter().map(|a| a.lines).sum();
        out.push_str(&format!(
            "\n## 内置资源与样例（{} 个文件，{} 行）\n\n",
            assets.len(),
            asset_lines
        ));
        out.push_str("| 文件 | 说明 | 行数 |\n|---|---|---:|\n");
        for a in assets {
            out.push_str(&format!(
                "| {} | {} | {} |\n",
                code_span(&a.path),
                a.doc,
                a.lines
            ));
        }
    }
    out
}
