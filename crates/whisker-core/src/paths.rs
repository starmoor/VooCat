//! 目录约定。环境变量 `VOOCAT_HOME` 可整体改道，测试与便携模式靠它。

use std::{
    env, io,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppDirs {
    pub home: PathBuf,
}

impl AppDirs {
    /// 探测根目录，优先级：`VOOCAT_HOME`、系统的应用数据目录、家目录下的 `.voocat`。
    pub fn detect() -> io::Result<AppDirs> {
        if let Some(p) = env::var_os("VOOCAT_HOME") {
            return Ok(AppDirs {
                home: PathBuf::from(p),
            });
        }
        if let Some(p) = env::var_os("APPDATA") {
            return Ok(AppDirs {
                home: PathBuf::from(p).join("VooCat"),
            });
        }
        let home = env::var_os("HOME")
            .or_else(|| env::var_os("USERPROFILE"))
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no home directory"))?;
        Ok(AppDirs {
            home: PathBuf::from(home).join(".voocat"),
        })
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
}
