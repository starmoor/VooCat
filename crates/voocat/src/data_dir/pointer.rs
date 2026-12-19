//! 数据目录启动日志输出与自定义路径指针文件校验、读取和原子保存。

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use whisker_core::{
    logging::Logger,
    paths::{
        AppDirs, MAX_POINTER_BYTES, PointerRead, ResolvedDataDir, can_use_dir_with, display_path,
        parse_pointer_text, probe_dir_writable, read_pointer_file,
    },
};

use super::{MigrationReport, fs_ops::same_path};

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
