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

/// `2026-12-15` 或 `20261215` 都认。
fn parse_day(text: &str) -> io::Result<LocalDay> {
    let digits: String = text.chars().filter(|c| c.is_ascii_digit()).collect();
    let value = digits
        .parse::<u32>()
        .ok()
        .filter(|v| (1900_0101..=2999_1231).contains(v));
    match value {
        Some(v) => Ok(LocalDay(v)),
        None => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("--day 的值不对：{text}，应形如 2026-12-15"),
        )),
    }
}

fn human(ms: u64) -> String {
    let minutes = ms / 60_000;
    if minutes < 60 {
        format!("{minutes} 分钟")
    } else {
        format!("{} 小时 {} 分钟", minutes / 60, minutes % 60)
    }
}
