//! 手动定时提醒：用户在命令行里加的提醒，存成 JSON，运行中的实例启动时读入。

use std::{io, path::Path};

use serde::{Deserialize, Serialize};
use whisker_core::mind::Reminder;

/// 存盘用的一条提醒。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReminderEntry {
    pub id: String,
    pub text: String,
    /// 间隔，毫秒。
    pub every_ms: u64,
    /// 只在这个本地时间段内提醒，`9:00` 这样的字符串。None 表示不限。
    pub from: Option<String>,
    pub to: Option<String>,
}

impl ReminderEntry {
    pub fn to_reminder(&self) -> Reminder {
        Reminder {
            id: self.id.clone(),
            text: self.text.clone(),
            every_ms: self.every_ms,
            from_secs: self.from.as_deref().and_then(parse_clock).unwrap_or(0),
            to_secs: self.to.as_deref().and_then(parse_clock).unwrap_or(0),
        }
    }
}

/// 读提醒表。文件不存在当作空表。
pub fn load(path: &Path) -> io::Result<Vec<ReminderEntry>> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    let entries: Vec<ReminderEntry> = serde_json::from_str(&text)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, format!("提醒表读不出来：{e}")))?;
    // 命令行加提醒时已经验过时刻，手改文件可能写坏。坏了就报出来，不悄悄当零点，否则提醒会在另一个时间段响。
    for entry in &entries {
        for (name, clock) in [("from", &entry.from), ("to", &entry.to)] {
            if let Some(clock) = clock
                && parse_clock(clock).is_none()
            {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("提醒表读不出来：{} 的 {name} 不是时刻：{clock}", entry.id),
                ));
            }
        }
    }
    Ok(entries)
}

/// 写提醒表，先写临时文件再改名。
pub fn save(path: &Path, entries: &[ReminderEntry]) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let text =
        serde_json::to_string_pretty(entries).map_err(|e| io::Error::other(e.to_string()))?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path)
}

/// `45m`、`2h`、`90`、`1h30m` 都认，单位缺省是分钟。
pub fn parse_duration(text: &str) -> Option<u64> {
    let text = text.trim().to_ascii_lowercase();
    if text.is_empty() {
        return None;
    }
    let mut total_min: u64 = 0;
    let mut number = String::new();
    let mut saw_unit = false;
    for ch in text.chars() {
        if ch.is_ascii_digit() {
            number.push(ch);
            continue;
        }
        let unit = match ch {
            'h' => 60,
            'm' => 1,
            _ => return None,
        };
        let value: u64 = number.parse().ok()?;
        if value > 100_000 {
            return None;
        }
        total_min += value * unit;
        number.clear();
        saw_unit = true;
    }
    if !number.is_empty() {
        if saw_unit {
            return None;
        }
        let value: u64 = number.parse().ok()?;
        if value > 100_000 {
            return None;
        }
        total_min += value;
    }
    (total_min > 0).then(|| total_min * 60_000)
}

/// `9:00` 或 `09:30` 换成自零点起的秒数。
pub fn parse_clock(text: &str) -> Option<u32> {
    let (h, m) = text.trim().split_once(':')?;
    let hours: u32 = h.parse().ok()?;
    let minutes: u32 = m.parse().ok()?;
    (hours < 24 && minutes < 60).then_some(hours * 3600 + minutes * 60)
}

/// 自零点起的秒数换成 `9:00` 这样的写法。
pub fn format_clock(secs: u32) -> String {
    format!("{:02}:{:02}", secs / 3600, secs % 3600 / 60)
}

#[cfg(test)]
mod cases {
    use super::*;

    #[test]
    fn durations() {
        assert_eq!(parse_duration("45m"), Some(45 * 60_000));
        assert_eq!(parse_duration("2h"), Some(120 * 60_000));
        assert_eq!(parse_duration("90"), Some(90 * 60_000));
        assert_eq!(parse_duration("1h30m"), Some(90 * 60_000));
        assert_eq!(parse_duration(" 1H30M "), Some(90 * 60_000));
        assert_eq!(parse_duration("0"), None);
        // 缺数字、小数、带正负号、中间夹空格都不认，不猜用户的意思。
        assert_eq!(
            (
                parse_duration("abc"),
                parse_duration("1x"),
                parse_duration("m"),
                parse_duration("h30"),
                parse_duration("1.5h"),
                parse_duration("+45m"),
                parse_duration("1h 30m"),
                parse_duration("1h30"),
                parse_duration("45mm"),
            ),
            (None, None, None, None, None, None, None, None, None)
        );
    }

    #[test]
    fn clocks() {
        assert_eq!(parse_clock("9:00"), Some(9 * 3600));
        assert_eq!(parse_clock("09:30"), Some(9 * 3600 + 1800));
        assert_eq!(parse_clock(" 9:0 "), Some(9 * 3600));
        assert_eq!(parse_clock("24:00"), None);
        assert_eq!(parse_clock("9:60"), None);
        assert_eq!(parse_clock("nine"), None);
        // 缺小时、缺分钟、多一段都不认。
        assert_eq!(
            (parse_clock("9"), parse_clock(":30"), parse_clock("9:00:00")),
            (None, None, None)
        );
    }

    #[test]
    fn bad_clock_in_the_file_is_reported_not_zeroed() {
        let path =
            std::env::temp_dir().join(format!("voocat-reminders-bad-{}.json", std::process::id()));
        std::fs::write(
            &path,
            r#"[{"id":"r7","text":"站起来","every_ms":3600000,"from":"9h00","to":null}]"#,
        )
        .unwrap();
        let err = load(&path).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidData);
        assert!(
            err.to_string().contains("r7") && err.to_string().contains("9h00"),
            "{err}"
        );
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn entries_round_trip() {
        let dir = std::env::temp_dir().join(format!("voocat-reminders-{}", std::process::id()));
        let path = dir.join("reminders.json");
        assert!(load(&path).unwrap().is_empty());
        let entries = vec![ReminderEntry {
            id: "r1".into(),
            text: "看看远处".into(),
            every_ms: 3_600_000,
            from: Some("9:00".into()),
            to: Some("18:00".into()),
        }];
        save(&path, &entries).unwrap();
        assert_eq!(load(&path).unwrap(), entries);
        let reminder = entries[0].to_reminder();
        assert_eq!(
            (reminder.from_secs, reminder.to_secs),
            (9 * 3600, 18 * 3600)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
