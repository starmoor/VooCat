//! 目录约定。环境变量 `VOOCAT_HOME` 可整体改道，测试与便携模式靠它。

use std::{
    env,
    ffi::OsString,
    io,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppDirs {
    pub home: PathBuf,
}

impl AppDirs {
    /// 探测根目录，优先级：`VOOCAT_HOME`、系统的应用数据目录、家目录下的 `.voocat`。
    pub fn detect() -> io::Result<AppDirs> {
        let home = pick_home(
            env::var_os("VOOCAT_HOME"),
            env::var_os("APPDATA"),
            env::var_os("HOME").or_else(|| env::var_os("USERPROFILE")),
        )?;
        Ok(AppDirs { home })
    }

    /// 根目录及全部子目录建好。
    pub fn ensure(&self) -> io::Result<()> {
        for dir in [
            self.config_dir(),
            self.instances_dir(),
            self.mods_dir(),
            self.shared_dir(),
        ] {
            std::fs::create_dir_all(dir)?;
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

    pub fn instance_dir(&self, id: &str) -> PathBuf {
        self.instances_dir().join(id)
    }

    pub fn instance_logs_dir(&self, id: &str) -> PathBuf {
        self.instance_dir(id).join("logs")
    }
}

/// 按优先级挑根目录。设了却是空字符串的环境变量当没设，否则数据会悄悄落到当前目录。
fn pick_home(
    voocat_home: Option<OsString>,
    appdata: Option<OsString>,
    home: Option<OsString>,
) -> io::Result<PathBuf> {
    let non_empty = |v: OsString| (!v.is_empty()).then_some(v);
    if let Some(p) = voocat_home.and_then(non_empty) {
        return Ok(PathBuf::from(p));
    }
    if let Some(p) = appdata.and_then(non_empty) {
        return Ok(PathBuf::from(p).join("VooCat"));
    }
    let home = home
        .and_then(non_empty)
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no home directory"))?;
    Ok(PathBuf::from(home).join(".voocat"))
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
        // 只验证拼接逻辑，不动真实环境。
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
    fn home_priority_and_empty_vars() {
        let some = |s: &str| Some(OsString::from(s));
        assert_eq!(
            pick_home(some("/tmp/v"), some("C:/AppData"), some("C:/Users/u")).unwrap(),
            PathBuf::from("/tmp/v")
        );
        assert_eq!(
            pick_home(None, some("C:/AppData"), some("C:/Users/u")).unwrap(),
            PathBuf::from("C:/AppData/VooCat")
        );
        assert_eq!(
            pick_home(None, None, some("C:/Users/u")).unwrap(),
            PathBuf::from("C:/Users/u/.voocat")
        );
        // 空字符串当没设，往下找。
        assert_eq!(
            pick_home(some(""), some(""), some("C:/Users/u")).unwrap(),
            PathBuf::from("C:/Users/u/.voocat")
        );
        assert!(pick_home(some(""), None, None).is_err());
    }
}
