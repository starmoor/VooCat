//! 就寝时间配置校验与归一化辅助（ID-91）：复用 `off_work` 严格 `HH:MM` 规则，默认 `"23:30"`，空字符串关闭。

use super::off_work;

/// 默认就寝提醒目标时间（`23:30`）。
pub const DEFAULT_BEDTIME_HHMM: &str = "23:30";

/// 生成默认就寝时间配置（`Some("23:30")`）。
pub fn default_bedtime_hhmm() -> Option<String> {
    Some(DEFAULT_BEDTIME_HHMM.to_string())
}

/// 归一化并严格校验 `bedtime_hhmm`：
/// - `None` 或空白字符串 → `Ok(None)`（显式关闭熬夜/通宵提醒）
/// - 合法 `HH:MM`（`00:00..=23:59`）→ `Ok(Some("HH:MM"))`
/// - 其他非法格式 → `Err(说明)`
pub fn normalize_bedtime_hhmm(raw: Option<&str>) -> Result<Option<String>, String> {
    let Some(s) = raw else {
        return Ok(None);
    };
    if s.trim().is_empty() {
        return Ok(None);
    }
    off_work::normalize_hhmm(s)
        .map(Some)
        .ok_or_else(|| format!("bedtime_hhmm 格式须为 HH:MM（00:00..=23:59）或留空关闭：{s}"))
}

/// 运行时解析 `bedtime_hhmm` 为 `(hour, minute)`；`None` 或非法值视为关闭。
pub fn parse_bedtime_hhmm(raw: Option<&str>) -> Option<(u8, u8)> {
    off_work::parse_hhmm(raw?.trim())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{AppSettings, load, path, save};
    use std::io;
    use whisker_core::paths::AppDirs;

    fn temp_dirs(tag: &str) -> AppDirs {
        let dir = std::env::temp_dir().join(format!("voocat-bedtime-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let dirs = AppDirs { home: dir };
        dirs.ensure().unwrap();
        dirs
    }

    #[test]
    fn bedtime_hhmm_defaults_round_trips_and_validates() {
        let dirs = temp_dirs("rt");

        // 老配置缺失 bedtime_hhmm 时向后兼容默认 "23:30"。
        std::fs::write(path(&dirs), "volume = 60\n").unwrap();
        let legacy = load(&dirs).unwrap();
        assert_eq!(legacy.bedtime_hhmm.as_deref(), Some(DEFAULT_BEDTIME_HHMM));

        // 合法时间写入后回环一致。
        let custom = AppSettings {
            bedtime_hhmm: Some("00:30".into()),
            ..AppSettings::default()
        };
        save(&dirs, &custom).unwrap();
        let reloaded = load(&dirs).unwrap();
        assert_eq!(reloaded.bedtime_hhmm.as_deref(), Some("00:30"));
        assert_eq!(
            parse_bedtime_hhmm(reloaded.bedtime_hhmm.as_deref()),
            Some((0, 30))
        );

        // 空字符串归一化为 None（关闭提醒）。
        std::fs::write(path(&dirs), "bedtime_hhmm = \"   \"\n").unwrap();
        let disabled = load(&dirs).unwrap();
        assert_eq!(disabled.bedtime_hhmm, None);
        assert_eq!(parse_bedtime_hhmm(disabled.bedtime_hhmm.as_deref()), None);

        // 非法格式在读盘与落盘时均严格报错。
        for bad in ["25:00", "9:30", "23:60", "ab:cd"] {
            std::fs::write(path(&dirs), format!("bedtime_hhmm = \"{bad}\"\n")).unwrap();
            assert_eq!(
                load(&dirs).unwrap_err().kind(),
                io::ErrorKind::InvalidData,
                "非法值应报错：{bad}"
            );
            let bad_settings = AppSettings {
                bedtime_hhmm: Some(bad.into()),
                ..AppSettings::default()
            };
            assert_eq!(
                save(&dirs, &bad_settings).unwrap_err().kind(),
                io::ErrorKind::InvalidInput,
                "保存非法值应报错：{bad}"
            );
        }

        let _ = std::fs::remove_dir_all(&dirs.home);
    }
}
