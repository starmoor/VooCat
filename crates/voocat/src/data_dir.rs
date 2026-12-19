//! 数据目录启动自动迁移与自定义路径指针文件管理。
//! 子模块导航：无覆盖复制与路径归一化 `fs_ops`、迁移文件锁 `lock`、启动日志与指针管理 `pointer`、单元测试 `tests`。

#[cfg(test)]
use std::thread;
use std::{
    fs, io,
    path::{Path, PathBuf},
    time::Duration,
};

#[cfg(all(test, unix))]
use whisker_core::paths::probe_dir_writable;
use whisker_core::paths::{DataDirSource, ResolvedDataDir, display_path};
#[cfg(test)]
use whisker_core::{
    logging::Logger,
    paths::{AppDirs, MAX_POINTER_BYTES},
};

mod fs_ops;
mod lock;
mod pointer;

use lock::{LOCK_STALE_AFTER, LOCK_WAIT_TIMEOUT, MIGRATE_LOCK_FILE, MigrateLock, is_plain_dir};
pub use pointer::{log_startup, pending_pointer, save_pointer};

use fs_ops::{copy_tree_no_overwrite, dir_is_empty, paths_overlap};
#[cfg(test)]
use fs_ops::{normalize_best_effort, paths_overlap_windows};

/// 自动迁移识别的旧数据根目录已知子目录。
pub const KNOWN_ENTRIES: &[&str] = &["config", "instances", "mods", "shared", "fonts"];
/// 首次迁移前允许目标目录预先存在的空已知子目录（含崩溃日志目录 `logs`）。
const ALLOWED_EMPTY_SUBDIRS: &[&str] = &["config", "instances", "mods", "shared", "fonts", "logs"];

/// 旧数据目录向程序旁 `data/` 一次性迁移的执行报告。
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct MigrationReport {
    pub attempted: bool,
    pub from: Option<PathBuf>,
    pub to: Option<PathBuf>,
    pub moved: Vec<String>,
    pub copied: Vec<String>,
    pub skipped: usize,
    pub errors: Vec<String>,
    pub source_cleaned: bool,
}

/// 若满足触发条件，将旧默认用户目录中的已知数据一次性迁入 `<exe_dir>/data`。
/// 仅在未设置 `VOOCAT_HOME`、未配置非空指针文件、目标为可写 `<exe_dir>/data` 且为空/不存在时执行。
pub fn migrate_if_needed(resolved: &ResolvedDataDir) -> MigrationReport {
    if resolved.source != DataDirSource::Portable || resolved.pointer_present {
        return MigrationReport::default();
    }
    let Some(legacy) = resolved.legacy.as_deref() else {
        return MigrationReport::default();
    };
    migrate_with_rename(legacy, &resolved.dirs.home, |s, d| fs::rename(s, d))
}

fn target_ready_for_migration(target: &Path) -> Result<bool, String> {
    let chk = |p: &Path, e: io::Error| {
        format!(
            "检查目标数据目录失败，跳过自动迁移（{}）：{e}",
            display_path(p)
        )
    };
    match fs::symlink_metadata(target) {
        Ok(meta) if !meta.file_type().is_dir() => Err(format!(
            "目标数据路径不是普通目录，跳过自动迁移：{}",
            display_path(target)
        )),
        Ok(_) => {
            for entry in fs::read_dir(target).map_err(|e| chk(target, e))? {
                let entry = entry.map_err(|e| chk(target, e))?;
                let (name, path) = (entry.file_name(), entry.path());
                let meta = fs::symlink_metadata(&path).map_err(|e| chk(&path, e))?;
                if name == MIGRATE_LOCK_FILE && meta.file_type().is_file() {
                    continue;
                }
                if !name
                    .to_str()
                    .is_some_and(|n| ALLOWED_EMPTY_SUBDIRS.contains(&n))
                    || !meta.file_type().is_dir()
                    || !dir_is_empty(&path).map_err(|e| chk(&path, e))?
                {
                    return Ok(false);
                }
            }
            Ok(true)
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(true),
        Err(e) => Err(chk(target, e)),
    }
}

fn collect_candidates(legacy: &Path) -> Vec<&'static str> {
    KNOWN_ENTRIES
        .iter()
        .copied()
        .filter(|&name| {
            let src = legacy.join(name);
            is_plain_dir(&src) && dir_is_empty(&src).is_ok_and(|empty| !empty)
        })
        .collect()
}

fn migrate_with_rename<F>(legacy: &Path, target: &Path, rename_fn: F) -> MigrationReport
where
    F: FnMut(&Path, &Path) -> io::Result<()>,
{
    migrate_with_options(
        legacy,
        target,
        LOCK_WAIT_TIMEOUT,
        LOCK_STALE_AFTER,
        rename_fn,
    )
}

fn migrate_with_options<F>(
    legacy: &Path,
    target: &Path,
    lock_wait: Duration,
    lock_stale: Duration,
    mut rename_fn: F,
) -> MigrationReport
where
    F: FnMut(&Path, &Path) -> io::Result<()>,
{
    let mut report = MigrationReport::default();
    if !is_plain_dir(legacy) {
        return report;
    }
    if paths_overlap(legacy, target) {
        let msg = format!(
            "旧数据目录与目标目录重叠，跳过自动迁移：{} / {}",
            display_path(legacy),
            display_path(target)
        );
        report.errors.push(msg);
        return report;
    }
    let ready = |r: &mut MigrationReport| match target_ready_for_migration(target) {
        Ok(ok) => ok,
        Err(msg) => {
            r.errors.push(msg);
            false
        }
    };
    if !ready(&mut report) || collect_candidates(legacy).is_empty() {
        return report;
    }
    let _lock = match MigrateLock::acquire(target, lock_wait, lock_stale) {
        Ok(Some(guard)) => guard,
        Ok(None) => {
            let msg = format!(
                "等待跨实例迁移锁超时，跳过本次自动迁移：{}",
                display_path(target)
            );
            report.errors.push(msg);
            return report;
        }
        Err(msg) => {
            report.errors.push(msg);
            return report;
        }
    };
    // 获锁后重检目标与源候选，防止前一个并发实例已完成迁移。
    let candidates = collect_candidates(legacy);
    if !ready(&mut report) || candidates.is_empty() {
        return report;
    }
    report.attempted = true;
    report.from = Some(legacy.to_path_buf());
    report.to = Some(target.to_path_buf());
    if let Err(e) = fs::create_dir_all(target) {
        let msg = format!("创建目标数据目录失败（{}）：{e}", display_path(target));
        report.errors.push(msg);
        return report;
    }

    let mut copied_sources = Vec::new();
    for name in candidates {
        let (src, dst) = (legacy.join(name), target.join(name));
        if is_plain_dir(&dst) && dir_is_empty(&dst).is_ok_and(|empty| empty) {
            let _ = fs::remove_dir(&dst);
        }
        let prev_err = report.errors.len();
        let prev_skip = report.skipped;

        if fs::symlink_metadata(&dst).is_ok() {
            copy_tree_no_overwrite(&src, &dst, &mut report);
            if report.errors.len() == prev_err && report.skipped == prev_skip {
                report.copied.push(name.to_string());
                copied_sources.push(src);
            }
            continue;
        }

        match rename_fn(&src, &dst) {
            Ok(()) => report.moved.push(name.to_string()),
            Err(_) => {
                copy_tree_no_overwrite(&src, &dst, &mut report);
                if report.errors.len() == prev_err && report.skipped == prev_skip {
                    report.copied.push(name.to_string());
                    copied_sources.push(src);
                }
            }
        }
    }

    // 任一项失败或跳过均保留全部已复制源文件，保证零丢数。
    if !copied_sources.is_empty() && report.errors.is_empty() && report.skipped == 0 {
        let mut all_removed = true;
        for src in copied_sources {
            if let Err(e) = fs::remove_dir_all(&src) {
                all_removed = false;
                report.errors.push(format!(
                    "已复制但清理旧目录失败（{}）：{e}",
                    display_path(&src)
                ));
            }
        }
        report.source_cleaned = all_removed;
    }
    report
}

#[cfg(test)]
mod tests;
