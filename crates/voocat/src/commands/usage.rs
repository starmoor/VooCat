//! usage：读某一天的使用记录并汇总。默认今天。没有记录的日子按零算，不报错。

use std::{io, time::SystemTime};

use serde_json::json;
use whisker_core::{
    paths::AppDirs,
    time::{LocalDay, UnixMs, local_parts},
};

use crate::{cli::Opts, commands::default_platform, usage_log::UsageLog};

pub fn run(opts: &Opts, json: bool) -> io::Result<i32> {
    let dirs = AppDirs::detect()?;
    let log = UsageLog::open(dirs.shared_dir().join("usage"))?;
    let platform = default_platform();
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| UnixMs(d.as_millis() as u64))
        .unwrap_or_default();
    let day = match opts.get("day") {
        Some(text) => parse_day(text)?,
        None => local_parts(now, platform.local_offset_secs(now)).0,
    };
    let (spans, bad) = log.read(day)?;
    let summary = whisker_core::usage::summarize(&spans);
    if json {
        let by_category: Vec<_> = summary
            .by_category
            .iter()
            .map(|c| json!({"category": c.category.label(), "ms": c.ms}))
            .collect();
        let by_app: Vec<_> = summary
            .by_app
            .iter()
            .map(|a| json!({"app": a.app, "ms": a.ms}))
            .collect();
        println!(
            "{}",
            json!({
                "ok": true,
                "day": day.dashed(),
                "focused_ms": summary.focused_ms,
                "work_ms": summary.work_ms,
                "spans": summary.spans,
                "bad_lines": bad,
                "by_category": by_category,
                "by_app": by_app,
            })
        );
    } else {
        let parts: Vec<String> = summary
            .by_category
            .iter()
            .map(|c| format!("{} {}", c.category.label(), human(c.ms)))
            .collect();
        let apps: Vec<String> = summary
            .by_app
            .iter()
            .take(6)
            .map(|a| format!("{} {}", a.app, human(a.ms)))
            .collect();
        println!(
            "{} 有记录 {}，其中工作 {}。按类目：{}。按软件：{}",
            day.dashed(),
            human(summary.focused_ms),
            human(summary.work_ms),
            if parts.is_empty() {
                "无".to_string()
            } else {
                parts.join("，")
            },
            if apps.is_empty() {
                "无".to_string()
            } else {
                apps.join("，")
            }
        );
    }
    Ok(0)
}

/// `2026-12-15` 或 `20261215` 都认，别的一律报用法错误。
fn parse_day(text: &str) -> io::Result<LocalDay> {
    let bad = || {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("--day 的值不对：{text}，应形如 2026-12-15"),
        )
    };
    // 只认这两种写法。原先把非数字滤掉再解析，2026-99-99 这种不存在的日子会悄悄读成“零记录”。
    let b = text.as_bytes();
    let parts: [&[u8]; 3] = match b.len() {
        10 if b[4] == b'-' && b[7] == b'-' => [&b[0..4], &b[5..7], &b[8..10]],
        8 => [&b[0..4], &b[4..6], &b[6..8]],
        _ => return Err(bad()),
    };
    let mut ymd = [0u32; 3];
    for (slot, part) in ymd.iter_mut().zip(parts) {
        *slot = part
            .iter()
            .try_fold(0u32, |acc, &c| {
                c.is_ascii_digit().then(|| acc * 10 + u32::from(c - b'0'))
            })
            .ok_or_else(bad)?;
    }
    let [y, m, d] = ymd;
    let leap = y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
    let month_days = match m {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    let valid = (1900..=2999).contains(&y) && (1..=12).contains(&m) && d >= 1 && d <= month_days;
    valid
        .then_some(LocalDay(y * 10_000 + m * 100 + d))
        .ok_or_else(bad)
}

fn human(ms: u64) -> String {
    let minutes = ms / 60_000;
    if minutes < 60 {
        format!("{minutes} 分钟")
    } else {
        format!("{} 小时 {} 分钟", minutes / 60, minutes % 60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn day_must_be_a_real_date() {
        assert_eq!(parse_day("2026-12-15").unwrap(), LocalDay(20_261_215));
        assert_eq!(parse_day("20261215").unwrap(), LocalDay(20_261_215));
        assert_eq!(parse_day("20240229").unwrap(), LocalDay(20_240_229));
        // 不存在的日子、缺位、混进别的字符，都报用法错误，不悄悄读成零记录。
        for bad in [
            "2026-99-99",
            "2026-02-29",
            "2026-02-30",
            "2026-13-01",
            "2026-00-10",
            "2026-12-00",
            "2026-12",
            "2026121",
            "2026/12/15",
            " 2026-12-15",
            "x20261215",
            "today",
        ] {
            assert!(
                parse_day(bad).unwrap_err().kind() == io::ErrorKind::InvalidInput,
                "{bad}"
            );
        }
    }
}
