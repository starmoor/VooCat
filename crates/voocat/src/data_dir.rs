//! 数据目录启动自动迁移与自定义路径指针文件管理。

use std::{
    fs::{self, OpenOptions},
    io,
    path::{Path, PathBuf},
};

use whisker_core::{
    logging::Logger,
    paths::{
        AppDirs, DataDirSource, PointerRead, ResolvedDataDir, display_path, parse_pointer_text,
        read_pointer_file,
    },
};

/// 自动迁移识别的旧数据根目录已知子目录。
pub const KNOWN_ENTRIES: &[&str] = &["config", "instances", "mods", "shared", "fonts"];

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
    let parsed = parse_pointer_text(trimmed, exe_dir)
        .map_err(|msg| io::Error::new(io::ErrorKind::InvalidInput, msg))?
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "数据目录路径不能为空"))?;
    if let Ok(meta) = fs::metadata(&parsed)
        && !meta.is_dir()
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("目标路径不是目录：{}", display_path(&parsed)),
        ));
    }
    let pointer_path = AppDirs::pointer_file_path(exe_dir);
    let body = format!("{trimmed}\n");
    crate::settings::atomic_write(&pointer_path, body.as_bytes())?;
    Ok(parsed)
}

fn migrate_with_rename<F>(legacy: &Path, target: &Path, mut rename_fn: F) -> MigrationReport
where
    F: FnMut(&Path, &Path) -> io::Result<()>,
{
    let mut report = MigrationReport::default();
    let Ok(leg_meta) = fs::symlink_metadata(legacy) else {
        return report;
    };
    if !leg_meta.file_type().is_dir() {
        return report;
    }

    match fs::symlink_metadata(target) {
        Ok(meta) if !meta.file_type().is_dir() => {
            report.errors.push(format!(
                "目标数据路径不是普通目录，跳过自动迁移：{}",
                display_path(target)
            ));
            return report;
        }
        Ok(_) => match dir_is_empty(target) {
            Ok(true) => {}
            Ok(false) => return report,
            Err(e) => {
                report.errors.push(format!(
                    "检查目标数据目录失败，跳过自动迁移（{}）：{e}",
                    display_path(target)
                ));
                return report;
            }
        },
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => {
            report.errors.push(format!(
                "检查目标数据目录失败，跳过自动迁移（{}）：{e}",
                display_path(target)
            ));
            return report;
        }
    }

    if paths_overlap(legacy, target) {
        report.errors.push(format!(
            "旧数据目录与目标目录重叠，跳过自动迁移：{} / {}",
            display_path(legacy),
            display_path(target)
        ));
        return report;
    }

    let mut candidates = Vec::new();
    for &name in KNOWN_ENTRIES {
        let src = legacy.join(name);
        let Ok(meta) = fs::symlink_metadata(&src) else {
            continue;
        };
        if meta.file_type().is_dir() && dir_is_empty(&src).is_ok_and(|empty| !empty) {
            candidates.push(name);
        }
    }
    if candidates.is_empty() {
        return report;
    }

    report.attempted = true;
    report.from = Some(legacy.to_path_buf());
    report.to = Some(target.to_path_buf());

    if let Err(e) = fs::create_dir_all(target) {
        report.errors.push(format!(
            "创建目标数据目录失败（{}）：{e}",
            display_path(target)
        ));
        return report;
    }

    let mut copied_sources = Vec::new();
    for name in candidates {
        let src = legacy.join(name);
        let dst = target.join(name);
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

fn normalize_best_effort(path: &Path) -> PathBuf {
    if let Ok(canon) = fs::canonicalize(path) {
        return canon;
    }
    let mut tail = Vec::new();
    let mut cur = path;
    loop {
        if let Ok(canon) = fs::canonicalize(cur) {
            let mut out = canon;
            for part in tail.into_iter().rev() {
                out.push(part);
            }
            return out;
        }
        let Some(name) = cur.file_name() else {
            return path.to_path_buf();
        };
        tail.push(name.to_os_string());
        let Some(parent) = cur.parent() else {
            return path.to_path_buf();
        };
        cur = parent;
    }
}

fn same_path(a: &Path, b: &Path) -> bool {
    let na = normalize_best_effort(a);
    let nb = normalize_best_effort(b);
    if cfg!(windows) {
        na.to_string_lossy()
            .eq_ignore_ascii_case(&nb.to_string_lossy())
    } else {
        na == nb
    }
}

fn paths_overlap(a: &Path, b: &Path) -> bool {
    let na = normalize_best_effort(a);
    let nb = normalize_best_effort(b);
    if cfg!(windows) {
        let sa = na.to_string_lossy().to_ascii_lowercase();
        let sb = nb.to_string_lossy().to_ascii_lowercase();
        let sep = std::path::MAIN_SEPARATOR;
        sa == sb || sa.starts_with(&format!("{sb}{sep}")) || sb.starts_with(&format!("{sa}{sep}"))
    } else {
        na == nb || na.starts_with(&nb) || nb.starts_with(&na)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    struct TempRoot(PathBuf);

    impl TempRoot {
        fn new(tag: &str) -> Self {
            static CNT: AtomicU64 = AtomicU64::new(0);
            let dir = std::env::temp_dir().join(format!(
                "voocat-datadir-{tag}-{}-{}",
                std::process::id(),
                CNT.fetch_add(1, Ordering::Relaxed)
            ));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for TempRoot {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn seed_legacy(legacy: &Path) {
        for sub in ["config", "fonts", "instances/cat-1", "mods"] {
            fs::create_dir_all(legacy.join(sub)).unwrap();
        }
        fs::write(legacy.join("config/settings.toml"), "volume = 60\n").unwrap();
        fs::write(legacy.join("fonts/PingFang.ttc"), b"font-bytes").unwrap();
        fs::write(legacy.join("instances/cat-1/profile.json"), "{}").unwrap();
    }

    fn mk_res(
        root: &Path,
        target: &Path,
        legacy: &Path,
        source: DataDirSource,
        ptr: bool,
    ) -> ResolvedDataDir {
        ResolvedDataDir {
            dirs: AppDirs {
                home: target.to_path_buf(),
            },
            source,
            exe_dir: Some(root.to_path_buf()),
            legacy: Some(legacy.to_path_buf()),
            pointer_present: ptr,
            notes: Vec::new(),
        }
    }

    #[test]
    fn migrate_moves_known_entries_including_fonts_when_target_empty() {
        let root = TempRoot::new("move");
        let (legacy, target) = (root.0.join("legacy"), root.0.join("data"));
        seed_legacy(&legacy);
        fs::create_dir_all(&target).unwrap();
        let rep = migrate_if_needed(&mk_res(
            &root.0,
            &target,
            &legacy,
            DataDirSource::Portable,
            false,
        ));
        assert!(rep.attempted && rep.errors.is_empty(), "{:?}", rep.errors);
        assert_eq!(rep.moved, vec!["config", "instances", "fonts"]);
        assert_eq!(
            fs::read_to_string(target.join("config/settings.toml")).unwrap(),
            "volume = 60\n"
        );
        assert_eq!(
            fs::read(target.join("fonts/PingFang.ttc")).unwrap(),
            b"font-bytes"
        );
        assert!(!legacy.join("config").exists() && !legacy.join("fonts").exists());
        assert!(legacy.join("mods").exists());
    }

    #[test]
    fn migrate_skips_when_non_empty_env_pointer_or_overlap() {
        let root = TempRoot::new("skip");
        let (legacy, target) = (root.0.join("legacy"), root.0.join("data"));
        seed_legacy(&legacy);
        for (src, ptr) in [(DataDirSource::Env, false), (DataDirSource::Portable, true)] {
            assert!(!migrate_if_needed(&mk_res(&root.0, &target, &legacy, src, ptr)).attempted);
        }
        fs::create_dir_all(target.join("config")).unwrap();
        fs::write(target.join("config/settings.toml"), "volume = 99\n").unwrap();
        let res = mk_res(&root.0, &target, &legacy, DataDirSource::Portable, false);
        assert!(!migrate_if_needed(&res).attempted);
        assert_eq!(
            fs::read_to_string(target.join("config/settings.toml")).unwrap(),
            "volume = 99\n"
        );
        assert!(legacy.join("config/settings.toml").exists());

        // 4. 目标位于旧目录内部时不迁移。
        let nested = legacy.join("sub-data");
        let rep = migrate_with_rename(&legacy, &nested, |s, d| fs::rename(s, d));
        assert!(!rep.attempted);
        assert!(!rep.errors.is_empty());
    }

    #[test]
    fn migrate_cross_device_copy_cleans_source_and_preserves_on_error() {
        let root = TempRoot::new("copy");
        let legacy = root.0.join("legacy");
        let target = root.0.join("data");
        seed_legacy(&legacy);

        // 模拟跨盘 rename 失败，全部复制成功后清理源。
        let rep = migrate_with_rename(&legacy, &target, |_, _| {
            Err(io::Error::other("cross-device"))
        });
        assert!(rep.attempted);
        assert!(rep.errors.is_empty(), "{:?}", rep.errors);
        assert_eq!(rep.copied, vec!["config", "instances", "fonts"]);
        assert!(rep.source_cleaned);
        assert!(!legacy.join("config").exists());
        assert_eq!(
            fs::read(target.join("fonts/PingFang.ttc")).unwrap(),
            b"font-bytes"
        );

        // 目标文件冲突时绝不覆盖，且保留源文件。
        let legacy2 = root.0.join("legacy2");
        let target2 = root.0.join("data2");
        fs::create_dir_all(legacy2.join("config")).unwrap();
        fs::create_dir_all(target2.join("config")).unwrap();
        fs::write(legacy2.join("config/settings.toml"), "old").unwrap();
        fs::write(legacy2.join("config/extra.toml"), "new").unwrap();
        fs::write(target2.join("config/settings.toml"), "keep").unwrap();
        let mut r2 = MigrationReport::default();
        copy_tree_no_overwrite(&legacy2.join("config"), &target2.join("config"), &mut r2);
        assert_eq!(r2.skipped, 1);
        assert_eq!(
            fs::read_to_string(target2.join("config/settings.toml")).unwrap(),
            "keep"
        );
        assert_eq!(
            fs::read_to_string(target2.join("config/extra.toml")).unwrap(),
            "new"
        );
        assert_eq!(
            fs::read_to_string(legacy2.join("config/settings.toml")).unwrap(),
            "old"
        );

        // 模拟单文件复制遇到目录冲突（目标为文件而源为目录）时保留全部源目录。
        let legacy3 = root.0.join("legacy3");
        let target3 = root.0.join("data3");
        fs::create_dir_all(legacy3.join("config/sub")).unwrap();
        fs::write(legacy3.join("config/sub/a.txt"), "a").unwrap();
        let rep3 = migrate_with_rename(&legacy3, &target3, |_, dst| {
            // 在 rename 失败瞬间制造同名文件阻断目标写入。
            fs::create_dir_all(dst).unwrap();
            fs::write(dst.join("sub"), "blocker").unwrap();
            Err(io::Error::other("cross-device"))
        });
        assert!(!rep3.errors.is_empty());
        assert!(!rep3.source_cleaned);
        assert!(legacy3.join("config/sub/a.txt").exists());
        assert_eq!(
            fs::read_to_string(target3.join("config/sub")).unwrap(),
            "blocker"
        );
    }

    #[test]
    fn save_and_pending_pointer_round_trip() {
        let root = TempRoot::new("ptr");
        let exe = root.0.join("bin");
        let cur = exe.join("data");
        let next = root.0.join("custom");
        fs::create_dir_all(&exe).unwrap();
        assert_eq!(pending_pointer(&exe, &cur), None);

        let saved = save_pointer(&exe, &next.to_string_lossy()).unwrap();
        assert_eq!(saved, next);
        assert_eq!(
            pending_pointer(&exe, &cur),
            Some(next.to_string_lossy().into_owned())
        );
        assert_eq!(pending_pointer(&exe, &next), None);

        assert!(save_pointer(&exe, "  \n ").is_err());
        assert!(save_pointer(&exe, "a\nb").is_err());
        let file = root.0.join("not-a-dir");
        fs::write(&file, "x").unwrap();
        assert!(save_pointer(&exe, &file.to_string_lossy()).is_err());
    }
}
