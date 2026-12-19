//! 扫描 mods 目录、识别 `.disabled` 停用记号并按数量上限合并磁盘与内置 mod 来源列表。

use std::{
    io,
    path::{Path, PathBuf},
};

use super::super::ModReport;
use super::source::{Source, file_name};
use super::{BundledMod, DISABLED_SUFFIX, MAX_MODS};

/// 目录扫描后的来源、已停用 id 列表与扫描期非致命报告。
pub(super) struct DiscoveredSources {
    pub sources: Vec<Source>,
    pub paused: Vec<String>,
    pub reports: Vec<ModReport>,
}

/// 扫描 `root` 下的目录与 `.disabled` 记号，返回待预检来源、排序后的停用列表与扫描期报告。
/// 当 `root` 本身无法读取（非 `NotFound`）时返回 `Err(report)`。
pub(super) fn collect_sources(
    root: &Path,
    bundled: &[BundledMod],
) -> Result<DiscoveredSources, ModReport> {
    let mut reports = Vec::new();
    let entries = match std::fs::read_dir(root) {
        Ok(entries) => Some(entries),
        // 没有 mods 目录是常态：盘上一个都没有，内置的照装。
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => {
            return Err(ModReport {
                id: root.display().to_string(),
                ok: false,
                message: format!("mods 目录读不出来：{e}"),
            });
        }
    };
    let mut dirs: Vec<PathBuf> = Vec::new();
    let mut paused_list: Vec<String> = Vec::new();
    let mut unreadable: Option<io::Error> = None;
    if let Some(entries) = entries {
        for entry in entries {
            let entry = match entry {
                Ok(entry) => entry,
                Err(e) => {
                    unreadable.get_or_insert(e);
                    continue;
                }
            };
            let path = entry.path();
            let name = file_name(&path);
            if name.starts_with('.') || name == "__MACOSX" {
                continue;
            }
            let Ok(meta) = std::fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.file_type().is_dir() {
                dirs.push(path);
            } else if let Some(id) = name.strip_suffix(DISABLED_SUFFIX) {
                paused_list.push(id.to_string());
            }
        }
    }
    if let Some(e) = unreadable {
        reports.push(ModReport {
            id: root.display().to_string(),
            ok: false,
            message: format!("mods 目录里有条目读不出来：{e}"),
        });
    }
    dirs.sort();
    paused_list.sort();
    let paused = |id: &str| paused_list.iter().any(|p| p == id);
    let disk_cap = MAX_MODS.saturating_sub(bundled.len());
    let mut sources: Vec<Source> = Vec::new();
    for dir in dirs {
        let name = file_name(&dir);
        if paused(&name) {
            continue;
        }
        if sources.len() >= disk_cap {
            reports.push(ModReport {
                id: name,
                ok: false,
                message: format!(
                    "mod 太多了，一个实例最多装 {MAX_MODS} 个，按目录名排序取前 {disk_cap} 个"
                ),
            });
            continue;
        }
        sources.push(Source::Disk(dir));
    }
    for bundled_mod in bundled {
        if sources
            .iter()
            .any(|source| matches!(source, Source::Disk(dir) if file_name(dir) == bundled_mod.id))
        {
            continue;
        }
        if paused(bundled_mod.id) {
            continue;
        }
        sources.push(Source::Bundled(*bundled_mod));
    }
    Ok(DiscoveredSources {
        sources,
        paused: paused_list,
        reports,
    })
}
