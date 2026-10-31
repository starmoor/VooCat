//! 目录约定与数据根目录解析。按 `VOOCAT_HOME`、程序旁指针文件 `data-dir.txt`、程序旁 `data/` 与旧用户目录的顺序定位。

use std::{
    env,
    ffi::OsString,
    fs::{self, OpenOptions},
    io::{self, Read as _},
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

fn non_blank_os(v: OsString) -> Option<OsString> {
    match v.to_str() {
        Some(s) => {
            let trimmed = s.trim();
            (!trimmed.is_empty()).then(|| OsString::from(trimmed))
        }
        None => (!v.is_empty()).then_some(v),
    }
}

fn windows_ambiguous_path_reason(trimmed: &str) -> Option<&'static str> {
    let bytes = trimmed.as_bytes();
    if bytes.len() >= 2
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && !matches!(bytes.get(2), Some(b'\\' | b'/'))
    {
        return Some("不支持 Windows 盘符相对路径（如 C:foo），请填写完整路径");
    }
    if trimmed.starts_with('\\') && !trimmed.starts_with("\\\\") {
        return Some("不支持缺少盘符的 Windows 根路径（如 \\foo），请填写完整路径");
    }
    None
}

/// 按旧版约定计算用户默认目录：`<APPDATA>/VooCat` 或 `<HOME>/.voocat`。
pub fn legacy_home(appdata: Option<OsString>, home: Option<OsString>) -> Option<PathBuf> {
    if let Some(p) = appdata.and_then(non_blank_os) {
        return Some(PathBuf::from(p).join("VooCat"));
    }
    home.and_then(non_blank_os)
        .map(|p| PathBuf::from(p).join(".voocat"))
}

/// 解析指针文件文本（单行 UTF-8，忽略首尾空白与 BOM；相对路径相对 `exe_dir`）。
pub fn parse_pointer_text(raw: &str, exe_dir: &Path) -> Result<Option<PathBuf>, String> {
    let trimmed = raw.trim_start_matches('\u{feff}').trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if trimmed.len() > MAX_POINTER_BYTES {
        return Err(format!("路径长度超过 {MAX_POINTER_BYTES} 字节"));
    }
    if trimmed.chars().any(char::is_control) {
        return Err("仅支持单行路径且不能包含控制字符".to_string());
    }
    if let Some(reason) = windows_ambiguous_path_reason(trimmed) {
        return Err(reason.to_string());
    }
    let path = PathBuf::from(trimmed);
    #[cfg(windows)]
    {
        let has_prefix = path
            .components()
            .any(|c| matches!(c, std::path::Component::Prefix(_)));
        if path.has_root() && !path.is_absolute() {
            return Err("不支持缺少盘符的 Windows 根路径，请填写完整路径".to_string());
        }
        if has_prefix && !path.has_root() {
            return Err("不支持 Windows 盘符相对路径，请填写完整路径".to_string());
        }
    }
    if path.is_absolute() {
        Ok(Some(path))
    } else {
        Ok(Some(exe_dir.join(path)))
    }
}

/// 有界读取并解析 `<exe_dir>/data-dir.txt`。
pub fn read_pointer_file(path: &Path, exe_dir: &Path) -> PointerRead {
    let file = match fs::File::open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return PointerRead::Missing,
        Err(e) => return PointerRead::Invalid(format!("读取失败：{e}")),
    };
    let mut buf = Vec::new();
    if let Err(e) = file
        .take((MAX_POINTER_BYTES + 1) as u64)
        .read_to_end(&mut buf)
    {
        return PointerRead::Invalid(format!("读取失败：{e}"));
    }
    if buf.len() > MAX_POINTER_BYTES {
        return PointerRead::Invalid(format!("文件超过 {MAX_POINTER_BYTES} 字节上限"));
    }
    let text = match String::from_utf8(buf) {
        Ok(s) => s,
        Err(_) => return PointerRead::Invalid("不是合法的 UTF-8 文本".to_string()),
    };
    match parse_pointer_text(&text, exe_dir) {
        Ok(None) => PointerRead::Empty,
        Ok(Some(p)) => PointerRead::Valid(p),
        Err(msg) => PointerRead::Invalid(msg),
    }
}

/// 检查目录本身是否可写，或（尚不存在时）其最近已存在的祖先目录是否可写；遇到普通文件返回 `false`。
pub fn can_use_dir_with(dir: &Path, can_write: impl Fn(&Path) -> bool) -> bool {
    let mut cur = Some(dir);
    while let Some(p) = cur {
        if p.as_os_str().is_empty() {
            return false;
        }
        match fs::metadata(p) {
            Ok(meta) if meta.is_dir() => return can_write(p),
            Ok(_) => return false,
            Err(e) if e.kind() == io::ErrorKind::NotFound => cur = p.parent(),
            Err(_) => return false,
        }
    }
    false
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn env_override_wins() {
        let d = AppDirs {
            home: PathBuf::from("/tmp/voocat-test"),
        };
        assert_eq!(
            d.config_file(),
            PathBuf::from("/tmp/voocat-test/config/config.toml")
        );
        assert_eq!(
            d.instance_dir("cat-1"),
            PathBuf::from("/tmp/voocat-test/instances/cat-1")
        );
        assert_eq!(d.fonts_dir(), PathBuf::from("/tmp/voocat-test/fonts"));
    }

    #[test]
    fn id_safety() {
        assert!(is_safe_id("cat-1"));
        assert!(is_safe_id("a"));
        assert!(!is_safe_id(""));
        assert!(!is_safe_id("../x"));
        assert!(!is_safe_id("Cat"));
        assert!(!is_safe_id("a b"));
    }

    #[test]
    fn legacy_and_env_priority() {
        let some = |s: &str| Some(OsString::from(s));
        let env = AppDirs::resolve_with(
            some("/tmp/v"),
            None,
            some("/tmp/appdata"),
            some("/tmp/home"),
            |_| true,
        )
        .unwrap();
        assert_eq!(env.source, DataDirSource::Env);
        assert_eq!(env.dirs.home, PathBuf::from("/tmp/v"));

        let appdata =
            AppDirs::resolve_with(None, None, some("/tmp/appdata"), some("/tmp/home"), |_| {
                false
            })
            .unwrap();
        assert_eq!(appdata.source, DataDirSource::LegacyFallback);
        assert_eq!(appdata.dirs.home, PathBuf::from("/tmp/appdata/VooCat"));

        let home =
            AppDirs::resolve_with(some("  \t "), None, some(" "), some(" /tmp/home "), |_| {
                false
            })
            .unwrap();
        assert_eq!(home.source, DataDirSource::LegacyFallback);
        assert_eq!(home.dirs.home, PathBuf::from("/tmp/home/.voocat"));
        assert!(AppDirs::resolve_with(some("  "), None, None, None, |_| false).is_err());
    }

    #[test]
    fn pointer_parsing_rules() {
        let exe = Path::new("/tmp/app");
        assert_eq!(parse_pointer_text("   \r\n ", exe).unwrap(), None);
        assert_eq!(
            parse_pointer_text("\u{feff}  custom/data \n", exe).unwrap(),
            Some(PathBuf::from("/tmp/app/custom/data"))
        );
        assert_eq!(
            parse_pointer_text("/var/voocat\r\n", exe).unwrap(),
            Some(PathBuf::from("/var/voocat"))
        );
        assert!(parse_pointer_text("line1\nline2", exe).is_err());
        assert!(parse_pointer_text("bad\0path", exe).is_err());
        for bad in ["\\foo", "\\", "C:foo", "D:", "c:rel/dir"] {
            assert!(parse_pointer_text(bad, exe).is_err(), "{bad}");
        }
        for ok in [
            "C:\\data",
            "C:/data",
            "\\\\server\\share\\data",
            "\\\\?\\C:\\data",
        ] {
            assert_eq!(windows_ambiguous_path_reason(ok), None, "{ok}");
        }
    }

    #[test]
    fn resolve_pointer_portable_and_readonly_fallback() {
        static CNT: AtomicU64 = AtomicU64::new(0);
        let root = env::temp_dir().join(format!(
            "voocat-paths-{}-{}",
            std::process::id(),
            CNT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&root);
        let exe = root.join("bin");
        let appdata = root.join("appdata");
        fs::create_dir_all(&exe).unwrap();
        fs::create_dir_all(&appdata).unwrap();
        let ad = Some(appdata.clone().into_os_string());

        // 1. 默认程序旁 data/（可写，且不提前建目录）。
        let r =
            AppDirs::resolve_with(None, Some(&exe), ad.clone(), None, probe_dir_writable).unwrap();
        assert_eq!(r.source, DataDirSource::Portable);
        assert_eq!(r.dirs.home, exe.join("data"));
        assert!(!exe.join("data").exists());
        assert!(r.notes.is_empty());

        // 2. 指针文件优先于 data/（支持相对路径与尚未创建的子目录）。
        let ptr = AppDirs::pointer_file_path(&exe);
        fs::write(&ptr, "  ../store/sub \n").unwrap();
        let r =
            AppDirs::resolve_with(None, Some(&exe), ad.clone(), None, probe_dir_writable).unwrap();
        assert_eq!(r.source, DataDirSource::PointerFile);
        assert_eq!(r.dirs.home, exe.join("../store/sub"));
        assert!(r.pointer_present);

        // 3. 指针文件无效（多行或指向普通文件）时忽略并留提示，回落 data/ 且标记 pointer_present。
        fs::write(&ptr, "a\nb").unwrap();
        let r =
            AppDirs::resolve_with(None, Some(&exe), ad.clone(), None, probe_dir_writable).unwrap();
        assert_eq!(r.source, DataDirSource::Portable);
        assert!(r.pointer_present);
        assert!(!r.notes.is_empty());

        let blocker = root.join("file.txt");
        fs::write(&blocker, "x").unwrap();
        fs::write(&ptr, blocker.to_string_lossy().as_bytes()).unwrap();
        let r =
            AppDirs::resolve_with(None, Some(&exe), ad.clone(), None, probe_dir_writable).unwrap();
        assert_eq!(r.source, DataDirSource::Portable);
        assert!(r.pointer_present);
        assert!(!r.notes.is_empty());

        // 4. 程序目录不可写时回退旧默认用户目录。
        let _ = fs::remove_file(&ptr);
        let r = AppDirs::resolve_with(None, Some(&exe), ad, None, |_| false).unwrap();
        assert_eq!(r.source, DataDirSource::LegacyFallback);
        assert_eq!(r.dirs.home, appdata.join("VooCat"));
        assert!(!r.notes.is_empty());

        let _ = fs::remove_dir_all(&root);
    }
}
