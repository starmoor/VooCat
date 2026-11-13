//! usage：读某一天（或最近多天）的使用记录并汇总，支持 `--summary` 产出脱敏猫味回顾小结。默认今天。没有记录的日子按零算，不报错。

use std::io;

use serde_json::json;
use whisker_core::{
    paths::AppDirs,
    perceive::FocusSpan,
    time::{LocalDay, UnixMs, local_parts},
};

use crate::{cli::Opts, commands::default_platform, usage_log::UsageLog, usage_summary};

const MAX_SUMMARY_DAYS: u32 = 31;

pub fn run(opts: &Opts, json: bool) -> io::Result<i32> {
    let dirs = AppDirs::detect()?;
    let log = UsageLog::open(dirs.shared_dir().join("usage"))?;
    let platform = default_platform();
    let now = UnixMs(crate::crash::unix_ms_now());
    let offset_secs = platform.local_offset_secs(now);
    let today = local_parts(now, offset_secs).0;
    let output = render(&log, opts, json, today, offset_secs)?;
    println!("{output}");
    Ok(0)
}

fn render(
    log: &UsageLog,
    opts: &Opts,
    json: bool,
    today: LocalDay,
    offset_secs: i32,
) -> io::Result<String> {
    let day = match opts.get("day").or_else(|| opts.get("date")) {
        Some(text) => parse_day(text)?,
        None => today,
    };

    if opts.has("summary") {
        let days = parse_days(opts)?;
        let (spans, bad, label) = read_span_window(log, day, days)?;
        let recap = if days == 1 {
            usage_summary::summarize_day(day, &spans, offset_secs)
        } else {
            usage_summary::summarize_with_label(label, &spans, offset_secs)
        };
        if json {
            let mut value = serde_json::to_value(&recap)
                .map_err(|e| io::Error::other(format!("序列化使用回顾失败：{e}")))?;
            if let Some(obj) = value.as_object_mut() {
                obj.insert("ok".into(), json!(true));
                obj.insert("bad_lines".into(), json!(bad));
            }
            return Ok(value.to_string());
        }
        return Ok(usage_summary::format_recap_text(&recap));
    }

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
        Ok(json!({
            "ok": true,
            "day": day.dashed(),
            "focused_ms": summary.focused_ms,
            "work_ms": summary.work_ms,
            "spans": summary.spans,
            "bad_lines": bad,
            "by_category": by_category,
            "by_app": by_app,
        })
        .to_string())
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
        Ok(format!(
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
        ))
    }
}

fn parse_days(opts: &Opts) -> io::Result<u32> {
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

fn read_span_window(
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
fn prev_day(day: LocalDay) -> LocalDay {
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
    let month_days = days_in_month(y, m);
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
    use std::path::PathBuf;
    use whisker_core::apps::Category;

    fn temp_usage_dir(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("voocat_usage_cmd_{tag}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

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

    #[test]
    fn prev_day_handles_month_year_and_leap_boundaries() {
        assert_eq!(prev_day(LocalDay(20_260_101)), LocalDay(20_251_231));
        assert_eq!(prev_day(LocalDay(20_240_301)), LocalDay(20_240_229));
        assert_eq!(prev_day(LocalDay(20_260_301)), LocalDay(20_260_228));
    }

    #[test]
    fn summary_flag_outputs_text_and_sanitized_json() {
        let dir = temp_usage_dir("summary");
        let mut log = UsageLog::open(dir.clone()).unwrap();
        let day = LocalDay(20_261_218);
        let offset = 8 * 3600;
        // 2026-12-18 10:00 UTC+8 = 2026-12-18 02:00 UTC
        let start = 1_797_523_200_000 + 10 * 3_600_000;
        let span = FocusSpan {
            app: r"C:\Secret\InternalApp.exe".into(),
            category: Category::Work,
            title: "绝密工资表.xlsx".into(),
            start: UnixMs(start),
            end: UnixMs(start + 90 * 60_000),
        };
        log.append(&span, offset).unwrap();

        let opts = Opts::parse(
            &["--summary", "--date", "2026-12-18"],
            &["day", "date", "days"],
            &["summary"],
        )
        .unwrap();

        let text = render(&log, &opts, false, day, offset).unwrap();
        assert!(text.contains("2026-12-18 小结："));
        assert!(text.contains("工作"));
        assert!(!text.contains("InternalApp"));
        assert!(!text.contains("绝密工资表"));

        let json_out = render(&log, &opts, true, day, offset).unwrap();
        let val: serde_json::Value = serde_json::from_str(&json_out).unwrap();
        assert_eq!(val["ok"], true);
        assert_eq!(val["date"], "2026-12-18");
        assert_eq!(val["total_minutes"], 90);
        assert_eq!(val["work_minutes"], 90);
        assert_eq!(val["top_category"], "工作");
        assert!(!json_out.contains("InternalApp"));
        assert!(!json_out.contains("绝密工资表"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn summary_days_window_aggregates_multiple_days() {
        let dir = temp_usage_dir("days");
        let mut log = UsageLog::open(dir.clone()).unwrap();
        let day2 = LocalDay(20_261_218);
        let offset = 8 * 3600;
        let base = 1_797_523_200_000;
        log.append(
            &FocusSpan {
                app: "Steam".into(),
                category: Category::Game,
                title: "GameA".into(),
                start: UnixMs(base - 10 * 3_600_000),
                end: UnixMs(base - 9 * 3_600_000),
            },
            offset,
        )
        .unwrap();
        log.append(
            &FocusSpan {
                app: "Code".into(),
                category: Category::Work,
                title: "main.rs".into(),
                start: UnixMs(base + 10 * 3_600_000),
                end: UnixMs(base + 12 * 3_600_000),
            },
            offset,
        )
        .unwrap();

        let opts = Opts::parse(
            &["--summary", "--day", "2026-12-18", "--days", "2"],
            &["day", "date", "days"],
            &["summary"],
        )
        .unwrap();
        let json_out = render(&log, &opts, true, day2, offset).unwrap();
        let val: serde_json::Value = serde_json::from_str(&json_out).unwrap();
        assert_eq!(val["date"], "2026-12-17..2026-12-18");
        assert_eq!(val["total_minutes"], 180);
        assert_eq!(val["work_minutes"], 120);
        assert_eq!(val["leisure_minutes"], 60);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
