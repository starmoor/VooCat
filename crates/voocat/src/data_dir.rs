//! 数据目录启动自动迁移与自定义路径指针文件管理。

use std::{
    fs::{self, OpenOptions},
    io::{self, Write as _},
    path::{Component, Path, PathBuf},
    thread,
    time::{Duration, Instant, SystemTime},
};

use whisker_core::{
    logging::Logger,
    paths::{
        AppDirs, DataDirSource, MAX_POINTER_BYTES, PointerRead, ResolvedDataDir, can_use_dir_with,
        display_path, parse_pointer_text, probe_dir_writable, read_pointer_file,
    },
};

/// 自动迁移识别的旧数据根目录已知子目录。
pub const KNOWN_ENTRIES: &[&str] = &["config", "instances", "mods", "shared", "fonts"];
/// 首次迁移前允许目标目录预先存在的空已知子目录（含崩溃日志目录 `logs`）。
const ALLOWED_EMPTY_SUBDIRS: &[&str] = &["config", "instances", "mods", "shared", "fonts", "logs"];
const MIGRATE_LOCK_FILE: &str = ".voocat-migrate.lock";
const LOCK_STALE_AFTER: Duration = Duration::from_secs(30);
const LOCK_WAIT_TIMEOUT: Duration = Duration::from_millis(2500);
const LOCK_POLL_INTERVAL: Duration = Duration::from_millis(50);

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

/// 将数据目录解析提示与迁移结果记录到启动日志。
pub fn log_startup(logger: &mut Logger, resolved: &ResolvedDataDir, migration: &MigrationReport) {
    for note in &resolved.notes {
        logger.warn("data_dir", note);
    }
    logger.info(
        "data_dir",
        &format!(
            "数据目录：{}（来源：{}）",
            display_path(&resolved.dirs.home),
            resolved.source.label()
        ),
    );
    if migration.attempted {
        let from = migration.from.as_deref().map(display_path);
        let to = migration.to.as_deref().map(display_path);
        let msg = format!(
            "旧数据目录迁移 {} -> {}：移动 {} 项 {:?}，复制 {} 项 {:?}，跳过 {} 个已存在项，错误 {} 项，已清理复制源={}",
            from.as_deref().unwrap_or("-"),
            to.as_deref().unwrap_or("-"),
            migration.moved.len(),
            migration.moved,
            migration.copied.len(),
            migration.copied,
            migration.skipped,
            migration.errors.len(),
            migration.source_cleaned
        );
        if migration.errors.is_empty() && migration.skipped == 0 {
            logger.info("data_dir", &msg);
        } else {
            logger.warn("data_dir", &msg);
        }
        if !migration.errors.is_empty()
            && (!migration.moved.is_empty() || !migration.copied.is_empty())
        {
            logger.warn(
                "data_dir",
                &format!(
                    "旧数据仅部分迁入新目录，请核对并手动合并旧目录剩余项：{} -> {}",
                    from.as_deref().unwrap_or("-"),
                    to.as_deref().unwrap_or("-")
                ),
            );
        }
    }
    for err in &migration.errors {
        logger.warn("data_dir", err);
    }
}

/// 读取已保存但尚未生效（与当前运行根目录不同）的自定义指针目录。
pub fn pending_pointer(exe_dir: &Path, current_home: &Path) -> Option<String> {
    let pointer_path = AppDirs::pointer_file_path(exe_dir);
    match read_pointer_file(&pointer_path, exe_dir) {
        PointerRead::Valid(target) if !same_path(&target, current_home) => {
            Some(target.to_string_lossy().into_owned())
        }
        _ => None,
    }
}

/// 校验并原子保存自定义数据目录路径到 `<exe_dir>/data-dir.txt`（不搬移现有运行中数据）。
pub fn save_pointer(exe_dir: &Path, raw: &str) -> io::Result<PathBuf> {
    let trimmed = raw.trim_start_matches('\u{feff}').trim();
    if trimmed.len() + 1 > MAX_POINTER_BYTES {
        let msg = format!("路径长度超过 {} 字节上限", MAX_POINTER_BYTES - 1);
        return Err(io::Error::new(io::ErrorKind::InvalidInput, msg));
    }
    let parsed = parse_pointer_text(trimmed, exe_dir)
        .map_err(|msg| io::Error::new(io::ErrorKind::InvalidInput, msg))?
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "数据目录路径不能为空"))?;
    if fs::metadata(&parsed).is_ok_and(|meta| !meta.is_dir()) {
        let msg = format!("目标路径不是目录：{}", display_path(&parsed));
        return Err(io::Error::new(io::ErrorKind::InvalidInput, msg));
    }
    if !can_use_dir_with(&parsed, probe_dir_writable) {
        let msg = format!("目标数据目录不可写：{}", display_path(&parsed));
        return Err(io::Error::new(io::ErrorKind::PermissionDenied, msg));
    }
    let body = format!("{trimmed}\n");
    crate::settings::atomic_write(&AppDirs::pointer_file_path(exe_dir), body.as_bytes())?;
    Ok(parsed)
}

struct MigrateLock(PathBuf);

enum LockTry {
    Acquired,
    Busy,
    StaleRemoved,
}

impl MigrateLock {
    fn acquire(target: &Path, wait: Duration, stale: Duration) -> Result<Option<Self>, String> {
        let primary = target
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map(|p| p.join(MIGRATE_LOCK_FILE));
        let fallback = target.join(MIGRATE_LOCK_FILE);
        let lock_err =
            |p: &Path, e: io::Error| format!("创建迁移锁失败（{}）：{e}", display_path(p));
        let lock_path = match primary {
            Some(p) => match try_create_lock(&p, stale) {
                Ok(LockTry::Acquired) => return Ok(Some(Self(p))),
                Ok(LockTry::Busy | LockTry::StaleRemoved) => p,
                Err(e) if e.kind() == io::ErrorKind::PermissionDenied && is_plain_dir(target) => {
                    fallback
                }
                Err(e) => return Err(lock_err(&p, e)),
            },
            None => fallback,
        };
        let deadline = Instant::now() + wait;
        let mut stale_retries = 0u8;
        loop {
            match try_create_lock(&lock_path, stale) {
                Ok(LockTry::Acquired) => return Ok(Some(Self(lock_path))),
                Ok(LockTry::StaleRemoved) if stale_retries < 2 => stale_retries += 1,
                Ok(LockTry::Busy | LockTry::StaleRemoved) => {
                    let now = Instant::now();
                    if now >= deadline {
                        return Ok(None);
                    }
                    thread::sleep(LOCK_POLL_INTERVAL.min(deadline.saturating_duration_since(now)));
                }
                Err(e) => return Err(lock_err(&lock_path, e)),
            }
        }
    }
}

impl Drop for MigrateLock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn is_plain_dir(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_dir())
}

fn try_create_lock(path: &Path, stale_after: Duration) -> io::Result<LockTry> {
    match OpenOptions::new().write(true).create_new(true).open(path) {
        Ok(mut f) => {
            let _ = writeln!(f, "pid={}", std::process::id());
            Ok(LockTry::Acquired)
        }
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
            let stale = fs::symlink_metadata(path)
                .ok()
                .filter(|m| m.file_type().is_file())
                .and_then(|m| m.modified().ok())
                .and_then(|t| SystemTime::now().duration_since(t).ok())
                .is_some_and(|age| age > stale_after);
            if stale && fs::remove_file(path).is_ok() {
                Ok(LockTry::StaleRemoved)
            } else {
                Ok(LockTry::Busy)
            }
        }
        Err(e) => Err(e),
    }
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

fn dir_is_empty(dir: &Path) -> io::Result<bool> {
    Ok(fs::read_dir(dir)?.next().is_none())
}

fn copy_tree_no_overwrite(src: &Path, dst: &Path, report: &mut MigrationReport) {
    let meta = match fs::symlink_metadata(src) {
        Ok(m) => m,
        Err(e) => {
            report
                .errors
                .push(format!("读取源条目失败（{}）：{e}", display_path(src)));
            return;
        }
    };
    let ft = meta.file_type();
    if ft.is_symlink() {
        report
            .errors
            .push(format!("跳过符号链接并保留源条目：{}", display_path(src)));
        return;
    }
    if ft.is_file() {
        copy_file_no_overwrite(src, dst, report);
        return;
    }
    if !ft.is_dir() {
        report
            .errors
            .push(format!("跳过非常规条目并保留源条目：{}", display_path(src)));
        return;
    }
    if let Ok(dst_meta) = fs::symlink_metadata(dst)
        && !dst_meta.file_type().is_dir()
    {
        report.skipped += 1;
        report.errors.push(format!(
            "目标已存在同名非目录，拒绝覆盖：{}",
            display_path(dst)
        ));
        return;
    }
    if let Err(e) = fs::create_dir_all(dst) {
        report
            .errors
            .push(format!("创建目标子目录失败（{}）：{e}", display_path(dst)));
        return;
    }
    let entries = match fs::read_dir(src) {
        Ok(it) => it,
        Err(e) => {
            report
                .errors
                .push(format!("遍历源目录失败（{}）：{e}", display_path(src)));
            return;
        }
    };
    for entry in entries {
        let entry = match entry {
            Ok(e) => e,
            Err(e) => {
                report
                    .errors
                    .push(format!("读取目录项失败（{}）：{e}", display_path(src)));
                continue;
            }
        };
        let child_src = entry.path();
        let child_dst = dst.join(entry.file_name());
        copy_tree_no_overwrite(&child_src, &child_dst, report);
    }
}

fn copy_file_no_overwrite(src: &Path, dst: &Path, report: &mut MigrationReport) {
    let mut reader = match fs::File::open(src) {
        Ok(f) => f,
        Err(e) => {
            report
                .errors
                .push(format!("打开源文件失败（{}）：{e}", display_path(src)));
            return;
        }
    };
    let mut writer = match OpenOptions::new().write(true).create_new(true).open(dst) {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
            report.skipped += 1;
            return;
        }
        Err(e) => {
            report
                .errors
                .push(format!("创建目标文件失败（{}）：{e}", display_path(dst)));
            return;
        }
    };
    if let Err(e) = io::copy(&mut reader, &mut writer).and_then(|_| writer.sync_all()) {
        drop(writer);
        let _ = fs::remove_file(dst);
        report.errors.push(format!(
            "复制文件失败（{} -> {}）：{e}",
            display_path(src),
            display_path(dst)
        ));
    }
}

fn normalize_lexical(path: &Path) -> PathBuf {
    let (mut out, mut has_root, mut depth) = (PathBuf::new(), false, 0usize);
    for comp in path.components() {
        match comp {
            Component::Prefix(p) => out.push(p.as_os_str()),
            Component::RootDir => {
                out.push(comp.as_os_str());
                has_root = true;
            }
            Component::CurDir => {}
            Component::ParentDir if depth > 0 => {
                out.pop();
                depth -= 1;
            }
            Component::ParentDir if !has_root => out.push(comp.as_os_str()),
            Component::ParentDir => {}
            Component::Normal(part) => {
                out.push(part);
                depth += 1;
            }
        }
    }
    if out.as_os_str().is_empty() {
        PathBuf::from(".")
    } else {
        out
    }
}

fn normalize_best_effort(path: &Path) -> PathBuf {
    if let Ok(canon) = fs::canonicalize(path) {
        return canon;
    }
    let lexical = normalize_lexical(path);
    if let Ok(canon) = fs::canonicalize(&lexical) {
        return canon;
    }
    let (mut tail, mut cur) = (Vec::new(), lexical.as_path());
    loop {
        if let Ok(mut out) = fs::canonicalize(cur) {
            tail.into_iter().rev().for_each(|part| out.push(part));
            return out;
        }
        let (Some(name), Some(parent)) = (cur.file_name(), cur.parent()) else {
            return lexical;
        };
        tail.push(name.to_os_string());
        cur = parent;
    }
}

fn same_path(a: &Path, b: &Path) -> bool {
    let (na, nb) = (normalize_best_effort(a), normalize_best_effort(b));
    if cfg!(windows) {
        na.to_string_lossy()
            .eq_ignore_ascii_case(&nb.to_string_lossy())
    } else {
        na == nb
    }
}

fn paths_overlap_windows(a: &str, b: &str) -> bool {
    let norm = |s: &str| {
        s.replace('/', "\\")
            .to_ascii_lowercase()
            .trim_end_matches('\\')
            .to_string()
    };
    let (sa, sb) = (norm(a), norm(b));
    !sa.is_empty()
        && !sb.is_empty()
        && (sa == sb
            || sa.strip_prefix(&sb).is_some_and(|r| r.starts_with('\\'))
            || sb.strip_prefix(&sa).is_some_and(|r| r.starts_with('\\')))
}

fn paths_overlap(a: &Path, b: &Path) -> bool {
    let (na, nb) = (normalize_best_effort(a), normalize_best_effort(b));
    if cfg!(windows) {
        paths_overlap_windows(&na.to_string_lossy(), &nb.to_string_lossy())
    } else {
        na == nb || na.starts_with(&nb) || nb.starts_with(&na)
    }
}

#[cfg(test)]
mod tests;
