//! 自动更新偏好持久化（`<数据根>/config/update.conf`）：保存自定义更新链接与启动静默检查开关。

use std::{fs, io, path::PathBuf};

use whisker_core::paths::AppDirs;

/// 持久化的自动更新偏好设置。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct UpdatePrefs {
    /// 启动后是否延迟静默检查更新（默认 `true`）。
    pub(crate) auto_check: bool,
    /// 自定义更新链接（空串表示使用内置默认 GitHub Releases 地址）。
    pub(crate) custom_url: String,
}

impl Default for UpdatePrefs {
    fn default() -> Self {
        Self {
            auto_check: true,
            custom_url: String::new(),
        }
    }
}

fn prefs_path(dirs: &AppDirs) -> PathBuf {
    dirs.config_dir().join("update.conf")
}

/// 读取 `<数据根>/config/update.conf`；不存在或不可读时返回默认配置。
pub(crate) fn load(dirs: &AppDirs) -> UpdatePrefs {
    let Ok(text) = fs::read_to_string(prefs_path(dirs)) else {
        return UpdatePrefs::default();
    };
    parse(&text)
}

/// 原子保存更新配置到 `<数据根>/config/update.conf`。
pub(crate) fn save(dirs: &AppDirs, prefs: &UpdatePrefs) -> io::Result<()> {
    let body = format!(
        "auto_check={}\ncustom_url={}\n",
        if prefs.auto_check { "true" } else { "false" },
        prefs.custom_url.trim().replace(['\r', '\n'], "")
    );
    crate::settings::atomic_write(&prefs_path(dirs), body.as_bytes())
}

fn parse(text: &str) -> UpdatePrefs {
    let mut prefs = UpdatePrefs::default();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let Some((k, v)) = trimmed.split_once('=') else {
            continue;
        };
        match k.trim() {
            "auto_check" => {
                let lower = v.trim().to_ascii_lowercase();
                if matches!(lower.as_str(), "false" | "0" | "no" | "off") {
                    prefs.auto_check = false;
                } else if matches!(lower.as_str(), "true" | "1" | "yes" | "on") {
                    prefs.auto_check = true;
                }
            }
            "custom_url" => {
                prefs.custom_url = v.trim().to_string();
            }
            _ => {}
        }
    }
    prefs
}
