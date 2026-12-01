//! 数据目录迁移的文件树无覆盖复制、空目录判断与跨平台路径归一化/重叠检测辅助。

use std::{
    fs::{self, OpenOptions},
    io,
    path::{Component, Path, PathBuf},
};

use whisker_core::paths::display_path;

use super::MigrationReport;

pub(super) fn dir_is_empty(dir: &Path) -> io::Result<bool> {
    Ok(fs::read_dir(dir)?.next().is_none())
}

pub(super) fn copy_tree_no_overwrite(src: &Path, dst: &Path, report: &mut MigrationReport) {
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

pub(super) fn normalize_lexical(path: &Path) -> PathBuf {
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

pub(super) fn normalize_best_effort(path: &Path) -> PathBuf {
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

pub(super) fn same_path(a: &Path, b: &Path) -> bool {
    let (na, nb) = (normalize_best_effort(a), normalize_best_effort(b));
    if cfg!(windows) {
        na.to_string_lossy()
            .eq_ignore_ascii_case(&nb.to_string_lossy())
    } else {
        na == nb
    }
}

pub(super) fn paths_overlap_windows(a: &str, b: &str) -> bool {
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

pub(super) fn paths_overlap(a: &Path, b: &Path) -> bool {
    let (na, nb) = (normalize_best_effort(a), normalize_best_effort(b));
    if cfg!(windows) {
        paths_overlap_windows(&na.to_string_lossy(), &nb.to_string_lossy())
    } else {
        na == nb || na.starts_with(&nb) || nb.starts_with(&na)
    }
}
