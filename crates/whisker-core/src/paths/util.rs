//! 数据根目录解析流程、实例编号校验与日志路径格式化工具。

use std::{
    env,
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
};

use super::{
    AppDirs, DataDirSource, PointerRead, ResolvedDataDir, can_use_dir_with, legacy_home,
    non_blank_os, read_pointer_file,
};

impl AppDirs {
    /// 供测试与纯临时目录校验调用的可注入解析入口。
    pub fn resolve_with<F>(
        voocat_home: Option<OsString>,
        exe_dir: Option<&Path>,
        appdata: Option<OsString>,
        home: Option<OsString>,
        can_write: F,
    ) -> io::Result<ResolvedDataDir>
    where
        F: Fn(&Path) -> bool,
    {
        let legacy = legacy_home(appdata, home);
        let exe_owned = exe_dir.map(Path::to_path_buf);

        if let Some(p) = voocat_home.and_then(non_blank_os) {
            return Ok(ResolvedDataDir {
                dirs: AppDirs {
                    home: PathBuf::from(p),
                },
                source: DataDirSource::Env,
                exe_dir: exe_owned,
                legacy,
                pointer_present: false,
                notes: Vec::new(),
            });
        }

        let mut notes = Vec::new();
        let mut pointer_present = false;
        if let Some(exe) = exe_dir {
            let pointer_path = Self::pointer_file_path(exe);
            match read_pointer_file(&pointer_path, exe) {
                PointerRead::Missing | PointerRead::Empty => {}
                PointerRead::Valid(target) => {
                    pointer_present = true;
                    if can_use_dir_with(&target, &can_write) {
                        return Ok(ResolvedDataDir {
                            dirs: AppDirs { home: target },
                            source: DataDirSource::PointerFile,
                            exe_dir: exe_owned,
                            legacy,
                            pointer_present,
                            notes,
                        });
                    }
                    notes.push(format!(
                        "忽略指针文件 {}：目标路径不可写或不是目录（{}）",
                        display_path(&pointer_path),
                        display_path(&target)
                    ));
                }
                PointerRead::Invalid(reason) => {
                    pointer_present = true;
                    notes.push(format!(
                        "忽略无效指针文件 {}：{reason}",
                        display_path(&pointer_path)
                    ));
                }
            }

            // 此处有意用 `fs::metadata` 跟随符号链接，允许用户主动将 `<exe_dir>/data` 软链到外部盘；
            // 自动迁移（`data_dir`）改用 `symlink_metadata` 不跟随符号链接，避免误把旧数据迁入外部目标。
            let portable = exe.join("data");
            let portable_ok = match fs::symlink_metadata(&portable) {
                Ok(_) => fs::metadata(&portable).is_ok_and(|m| m.is_dir()) && can_write(&portable),
                Err(e) if e.kind() == io::ErrorKind::NotFound => can_write(exe),
                Err(_) => false,
            };
            if portable_ok {
                return Ok(ResolvedDataDir {
                    dirs: AppDirs { home: portable },
                    source: DataDirSource::Portable,
                    exe_dir: exe_owned,
                    legacy,
                    pointer_present,
                    notes,
                });
            }
            notes.push(format!(
                "程序旁数据目录不可写或无效（{}），将尝试回退至旧默认用户目录",
                display_path(&portable)
            ));
        } else {
            notes.push("无法定位程序所在目录，将尝试回退至旧默认用户目录".to_string());
        }

        let leg = legacy
            .clone()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no home directory"))?;
        Ok(ResolvedDataDir {
            dirs: AppDirs { home: leg },
            source: DataDirSource::LegacyFallback,
            exe_dir: exe_owned,
            legacy,
            pointer_present,
            notes,
        })
    }
}

/// 返回当前可执行文件所在目录。
pub fn current_exe_dir() -> Option<PathBuf> {
    env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
}

/// 实例 id 只允许小写字母、数字与连字符，它会被拼进路径。
pub fn is_safe_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 40
        && s.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// 把路径转成适合放进日志与 JSON 的正斜杠字符串。
pub fn display_path(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/")
}
