//! reminder 三模式调度参数解析：支持周期（Interval）、每天定点（Daily）与单次定点（Once）。

use std::io;

use whisker_core::time::days_from_civil;

use crate::{cli::Opts, reminders};

use super::bad_input;

/// 命令行创建提醒的三模式调度参数。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AddSchedule {
    Interval {
        every_ms: u64,
        from: Option<String>,
        to: Option<String>,
    },
    Daily {
        clock: String,
        weekdays: Option<Vec<u8>>,
    },
    Once {
        at_unix_ms: u64,
        label: String,
    },
}

/// 解析三模式调度参数（`--every`、`--daily HH:MM [--weekdays ...]`、`--in <时长>`、`--once <时长或时间点>`），
/// 保持既有 `--every [--from --to]` 行为 100% 向后兼容，绝对时间按 `offset_secs` 本地时区解析。
pub fn parse_schedule_from_opts(
    opts: &Opts,
    now_ms: u64,
    offset_secs: i32,
) -> io::Result<AddSchedule> {
    let (every, daily, once_in, once_at) = (
        opts.get("every"),
        opts.get("daily"),
        opts.get("in"),
        opts.get("once"),
    );
    let (from_raw, to_raw) = (opts.get("from"), opts.get("to"));
    let weekdays_raw = opts.get("weekdays");
    let mode_count = usize::from(every.is_some())
        + usize::from(daily.is_some())
        + usize::from(once_in.is_some())
        + usize::from(once_at.is_some());
    if mode_count == 0 {
        return Err(bad_input(
            "reminder add 需要指定 --every（如 45m）、--daily（如 09:30）或 --in/--once",
        ));
    }
    if mode_count > 1 {
        return Err(bad_input("--every、--daily、--in、--once 只能四选一"));
    }

    if weekdays_raw.is_some() && daily.is_none() {
        return Err(bad_input("--weekdays 仅能配合 --daily 使用"));
    }
    if let Some(every) = every {
        let every_ms = reminders::parse_duration(every)
            .ok_or_else(|| bad_input(format!("--every 的值不对：{every}，可以写 45m、2h")))?;
        let opt_clock = |name: &str, raw: Option<&str>| -> io::Result<Option<String>> {
            match raw {
                None => Ok(None),
                Some(text) => reminders::parse_clock(text)
                    .map(|_| Some(text.to_string()))
                    .ok_or_else(|| bad_input(format!("--{name} 的值不对：{text}，应形如 9:00"))),
            }
        };
        let (from, to) = (opt_clock("from", from_raw)?, opt_clock("to", to_raw)?);
        if from.is_some() != to.is_some() {
            return Err(bad_input("--from 与 --to 要一起给"));
        }
        return Ok(AddSchedule::Interval { every_ms, from, to });
    }

    if from_raw.is_some() || to_raw.is_some() {
        return Err(bad_input("--from 与 --to 仅能配合 --every 使用"));
    }
    if let Some(daily) = daily {
        let weekdays = match weekdays_raw {
            None => None,
            Some(raw) => {
                let parsed = reminders::parse_weekdays(raw).map_err(bad_input)?;
                reminders::normalize_weekdays(&parsed)
            }
        };
        return Ok(AddSchedule::Daily {
            clock: parse_daily_clock(daily)?,
            weekdays,
        });
    }
    if let Some(raw_in) = once_in {
        let (at_unix_ms, label) = parse_once_in(raw_in, now_ms)?;
        return Ok(AddSchedule::Once { at_unix_ms, label });
    }
    let Some(once_at) = once_at else {
        return Err(bad_input(
            "reminder add 需要指定 --every（如 45m）、--daily（如 09:30）或 --in/--once",
        ));
    };
    let (at_unix_ms, label) = parse_once_spec(once_at, now_ms, offset_secs)?;
    Ok(AddSchedule::Once { at_unix_ms, label })
}

/// 校验并规范化每天定点时刻（`9:30` -> `"09:30"`）。
pub fn parse_daily_clock(raw: &str) -> io::Result<String> {
    reminders::parse_clock(raw)
        .map(reminders::format_clock)
        .ok_or_else(|| {
            bad_input(format!(
                "--daily 的时刻不对：{raw}，应为 24 小时制 HH:MM，如 09:30"
            ))
        })
}

/// 解析相对延迟单次提醒（如 `15m`、`1h30m`、`30`）。
pub fn parse_once_in(raw: &str, now_ms: u64) -> io::Result<(u64, String)> {
    let delta_ms = reminders::parse_duration(raw).ok_or_else(|| {
        bad_input(format!(
            "--in 的时长不对：{raw}，可写 15m、1h30m 或纯分钟数"
        ))
    })?;
    let at_unix_ms = now_ms
        .checked_add(delta_ms)
        .ok_or_else(|| bad_input("--in 的目标时间超出可表示范围"))?;
    Ok((at_unix_ms, format!("{}分钟后", delta_ms / 60_000)))
}

/// 解析单次提醒时间点：支持相对时长（`+15m`/`15m`）、`YYYY-MM-DD HH:MM`（按 `offset_secs` 本地时区）或毫秒时间戳。
pub fn parse_once_spec(raw: &str, now_ms: u64, offset_secs: i32) -> io::Result<(u64, String)> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(bad_input(
            "--once 不能为空，可写 15m、YYYY-MM-DD HH:MM 或毫秒时间戳",
        ));
    }
    if let Some(rel) = trimmed.strip_prefix('+') {
        return parse_once_in(rel, now_ms);
    }
    if trimmed.len() >= 10 && trimmed.chars().all(|c| c.is_ascii_digit()) {
        let ts: u64 = trimmed
            .parse()
            .map_err(|_| bad_input(format!("--once 时间戳无效：{raw}")))?;
        if ts == 0 {
            return Err(bad_input("--once 时间戳必须大于 0"));
        }
        return Ok((ts, format!("ts:{ts}")));
    }
    if let Some((date_part, time_part)) =
        trimmed.split_once(' ').or_else(|| trimmed.split_once('T'))
    {
        let (ts, norm_time) = parse_ymd_hm_local(date_part.trim(), time_part.trim(), offset_secs)
            .ok_or_else(|| {
            bad_input(format!(
                "--once 的日期时间格式不对：{raw}，应为 YYYY-MM-DD HH:MM"
            ))
        })?;
        return Ok((ts, format!("{} {norm_time}", date_part.trim())));
    }
    if let Some(delta_ms) = reminders::parse_duration(trimmed) {
        let at_unix_ms = now_ms
            .checked_add(delta_ms)
            .ok_or_else(|| bad_input("--once 的目标时间超出可表示范围"))?;
        return Ok((at_unix_ms, format!("{}分钟后", delta_ms / 60_000)));
    }
    Err(bad_input(format!(
        "--once 的时间不对：{raw}，可写 15m、YYYY-MM-DD HH:MM 或毫秒时间戳"
    )))
}

fn parse_ymd_hm_local(date: &str, time: &str, offset_secs: i32) -> Option<(u64, String)> {
    let mut parts = date.split('-');
    let year: i64 = parts.next()?.parse().ok()?;
    let month: u32 = parts.next()?.parse().ok()?;
    let day: u32 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || !(1970..=2100).contains(&year) || !(1..=12).contains(&month) {
        return None;
    }
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let max_day = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return None,
    };
    if day == 0 || day > max_day {
        return None;
    }
    let time_secs = reminders::parse_clock(time)?;
    let days = days_from_civil(year, month, day);
    let local_secs = days
        .checked_mul(86_400)?
        .checked_add(i64::from(time_secs))?;
    let utc_secs = local_secs.checked_sub(i64::from(offset_secs))?;
    let utc_ms = (utc_secs >= 0).then(|| (utc_secs as u64).checked_mul(1_000))??;
    Some((utc_ms, reminders::format_clock(time_secs)))
}
