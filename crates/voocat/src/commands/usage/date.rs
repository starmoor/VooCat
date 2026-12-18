//! usage 命令的日期解析、多天窗口读取与时长文案格式化。

use std::io;

use whisker_core::{perceive::FocusSpan, time::LocalDay};

use crate::{cli::Opts, usage_log::UsageLog};

const MAX_SUMMARY_DAYS: u32 = 31;

pub(super) fn parse_days(opts: &Opts) -> io::Result<u32> {
    let raw = opts
        .number::<u32>("days")
        .map_err(|msg| io::Error::new(io::ErrorKind::InvalidInput, msg))?;
    match raw {
        None => Ok(1),
        Some(n) if (1..=MAX_SUMMARY_DAYS).contains(&n) => Ok(n),
        Some(n) => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("--days 超出范围（1..={MAX_SUMMARY_DAYS}）：{n}"),
        )),
    }
}

pub(super) fn read_span_window(
    log: &UsageLog,
    end_day: LocalDay,
    days: u32,
) -> io::Result<(Vec<FocusSpan>, u32, String)> {
    let mut day_list = Vec::with_capacity(days as usize);
    let mut cur = end_day;
    for _ in 0..days {
        day_list.push(cur);
        cur = prev_day(cur);
    }
    day_list.reverse();
    let mut spans = Vec::new();
    let mut bad_total = 0u32;
    for &d in &day_list {
        let (day_spans, bad) = log.read(d)?;
        spans.extend(day_spans);
        bad_total = bad_total.saturating_add(bad);
    }
    let label = if days == 1 {
        end_day.dashed()
    } else {
        format!("{}..{}", day_list[0].dashed(), end_day.dashed())
    };
    Ok((spans, bad_total, label))
}

/// 推算前一公历日（支持跨月、跨年与闰年）。
pub(super) fn prev_day(day: LocalDay) -> LocalDay {
    let mut y = day.0 / 10_000;
    let mut m = day.0 / 100 % 100;
    let mut d = day.0 % 100;
    if d > 1 {
        d -= 1;
    } else {
        if m > 1 {
            m -= 1;
        } else {
            y = y.saturating_sub(1);
            m = 12;
        }
        d = days_in_month(y, m);
    }
    LocalDay(y * 10_000 + m * 100 + d)
}

fn days_in_month(y: u32, m: u32) -> u32 {
    let leap = y.is_multiple_of(4) && (!y.is_multiple_of(100) || y.is_multiple_of(400));
    match m {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// `2026-12-15` 或 `20261215` 都认，别的一律报用法错误。
pub(super) fn parse_day(text: &str) -> io::Result<LocalDay> {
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
    let month_days = days_in_month(y, m);
    let valid = (1900..=2999).contains(&y) && (1..=12).contains(&m) && d >= 1 && d <= month_days;
    valid
        .then_some(LocalDay(y * 10_000 + m * 100 + d))
        .ok_or_else(bad)
}

pub(super) fn human(ms: u64) -> String {
    let minutes = ms / 60_000;
    if minutes < 60 {
        format!("{minutes} 分钟")
    } else {
        format!("{} 小时 {} 分钟", minutes / 60, minutes % 60)
    }
}
