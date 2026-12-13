//! 目录约定与数据根目录解析。按 `VOOCAT_HOME`、程序旁指针文件 `data-dir.txt`、程序旁 `data/` 与旧用户目录的顺序定位。
//! 子模块导航：指针文件解析与可写性探测 `pointer`；目录解析与指针校验单元测试 `tests`。

mod pointer;
use pointer::non_blank_os;
#[cfg(test)]
use pointer::windows_ambiguous_path_reason;
pub use pointer::{can_use_dir_with, legacy_home, parse_pointer_text, read_pointer_file};

use std::{
    env,
    ffi::OsString,
    fs::{self, OpenOptions},
    io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

/// 最高优先级的数据目录环境变量名。
pub const DATA_DIR_ENV: &str = "VOOCAT_HOME";
/// 程序目录旁自定义数据目录指针文件名（单行 UTF-8，支持相对 `<exe_dir>`）。
pub const DATA_DIR_POINTER_FILE: &str = "data-dir.txt";
/// 指针文件最大读取字节数，避免误读超大文件。
pub const MAX_POINTER_BYTES: usize = 4096;

/// 数据根目录的命中来源。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DataDirSource {
    /// 非空环境变量 `VOOCAT_HOME`。
    Env,
    /// 程序目录旁 `data-dir.txt` 自定义路径。
    PointerFile,
    /// 默认程序目录旁 `data/`。
    Portable,
    /// 程序目录不可写或无法定位，回退至旧默认用户目录。
    LegacyFallback,
}

impl DataDirSource {
    /// 返回适合写入日志的简短中文来源标签。
    pub const fn label(self) -> &'static str {
        match self {
            Self::Env => "环境变量 VOOCAT_HOME",
            Self::PointerFile => "指针文件 data-dir.txt",
            Self::Portable => "程序旁 data 目录",
            Self::LegacyFallback => "旧默认用户目录（回退）",
        }
    }
}

/// 数据根目录解析结果，附带旧目录候选与需要写入启动日志的提示。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedDataDir {
    pub dirs: AppDirs,
    pub source: DataDirSource,
    pub exe_dir: Option<PathBuf>,
    pub legacy: Option<PathBuf>,
    /// 程序目录旁是否存在非空 `data-dir.txt`（即使解析失败或不可写也为真，用于阻断误迁移）。
    pub pointer_present: bool,
    /// 指针文件无效或回退旧目录时的可读日志说明。
    pub notes: Vec<String>,
}

/// 读取 `data-dir.txt` 的结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PointerRead {
    Missing,
    Empty,
    Valid(PathBuf),
    Invalid(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppDirs {
    pub home: PathBuf,
}

impl AppDirs {
    /// 探测根目录，优先级：`VOOCAT_HOME`、`<exe_dir>/data-dir.txt`、`<exe_dir>/data`、旧默认用户目录。
    pub fn detect() -> io::Result<AppDirs> {
        Ok(Self::resolve()?.dirs)
    }

    /// 解析根目录并返回来源、旧目录候选与提示信息。
    pub fn resolve() -> io::Result<ResolvedDataDir> {
        let exe_dir = current_exe_dir();
        Self::resolve_with(
            env::var_os(DATA_DIR_ENV),
            exe_dir.as_deref(),
            env::var_os("APPDATA"),
            env::var_os("HOME").or_else(|| env::var_os("USERPROFILE")),
            probe_dir_writable,
        )
    }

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

    /// 是否设置了非空 `VOOCAT_HOME` 环境变量。
    pub fn is_env_override() -> bool {
        env::var_os(DATA_DIR_ENV).and_then(non_blank_os).is_some()
    }

    /// 返回给定程序目录下的指针文件路径（`<exe_dir>/data-dir.txt`）。
    pub fn pointer_file_path(exe_dir: &Path) -> PathBuf {
        exe_dir.join(DATA_DIR_POINTER_FILE)
    }

    /// 根目录及全部子目录建好。
    pub fn ensure(&self) -> io::Result<()> {
        for dir in [
            self.config_dir(),
            self.instances_dir(),
            self.mods_dir(),
            self.shared_dir(),
        ] {
            fs::create_dir_all(dir)?;
        }
        Ok(())
    }

    pub fn config_dir(&self) -> PathBuf {
        self.home.join("config")
    }

    pub fn config_file(&self) -> PathBuf {
        self.config_dir().join("config.toml")
    }

    pub fn instances_dir(&self) -> PathBuf {
        self.home.join("instances")
    }

    pub fn mods_dir(&self) -> PathBuf {
        self.home.join("mods")
    }

    /// 跨实例共享的数据：使用记录、事件流。
    pub fn shared_dir(&self) -> PathBuf {
        self.home.join("shared")
    }

    /// 私有字体目录（如 `PingFang.ttc`）。
    pub fn fonts_dir(&self) -> PathBuf {
        self.home.join("fonts")
    }

    pub fn instance_dir(&self, id: &str) -> PathBuf {
        self.instances_dir().join(id)
    }

    pub fn instance_logs_dir(&self, id: &str) -> PathBuf {
        self.instance_dir(id).join("logs")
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

/// 通过 `create_new` 探测目录是否真实可写（兼容 Windows NTFS ACL），成功后立即删除临时探测文件。
pub fn probe_dir_writable(dir: &Path) -> bool {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let Ok(meta) = fs::metadata(dir) else {
        return false;
    };
    if !meta.is_dir() {
        return false;
    }
    let pid = std::process::id();
    for _ in 0..8 {
        let seq = SEQ.fetch_add(1, Ordering::Relaxed);
        let probe = dir.join(format!(".voocat-write-probe-{pid}-{seq}"));
        match OpenOptions::new().write(true).create_new(true).open(&probe) {
            Ok(file) => {
                drop(file);
                let _ = fs::remove_file(&probe);
                return true;
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(_) => return false,
        }
    }
    false
}

/// 把路径转成适合放进日志与 JSON 的正斜杠字符串。
pub fn display_path(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/")
}

#[cfg(test)]
mod tests;
