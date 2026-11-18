//! reminder：手动定时提醒的增删查，支持周期（Interval）、每天定点（Daily）与单次定点（Once）三种模式。
//! 改完提醒正在跑的实例重读一遍，没在跑也不报错。

use std::{
    io,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

use serde_json::{Value, json};
use whisker_core::{mind::ReminderSchedule, paths::AppDirs};

use crate::{
    cli::Opts,
    commands::control::{DEFAULT_ID, ReloadStatus, notify_reload},
    reminders::{self, ReminderEntry},
};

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
    },
    Once {
        at_unix_ms: u64,
        label: String,
    },
}

fn bad_input(msg: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, msg.into())
}

fn reminders_path() -> io::Result<std::path::PathBuf> {
    Ok(AppDirs::detect()?.config_dir().join("reminders.json"))
}

fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

fn finish(
    result: io::Result<Value>,
    json: bool,
    summary: impl Fn(&Value) -> String,
) -> io::Result<i32> {
    match result {
        Ok(value) => {
            if json {
                println!("{value}");
            } else {
                println!("{}", summary(&value));
            }
            Ok(0)
        }
        Err(e) => {
            if json {
                println!("{}", json!({"ok": false, "error": e.to_string()}));
                Ok(1)
            } else {
                Err(e)
            }
        }
    }
}

/// 改动落盘后叫实例重读的结果。通知成不成都不影响退出码：改动已经落盘了。
enum Notified {
    Reloaded,
    NotRunning,
    Failed(String),
}

impl Notified {
    fn as_str(&self) -> &'static str {
        match self {
            Notified::Reloaded => "reloaded",
            Notified::NotRunning => "not_running",
            Notified::Failed(_) => "failed",
        }
    }

    fn hint(&self) -> String {
        match self {
            Notified::Reloaded => "，实例已重读".to_string(),
            Notified::NotRunning => "，实例没在跑，下次启动时读入".to_string(),
            Notified::Failed(e) => format!("，但没通知到实例：{e}，重启实例后生效"),
        }
    }
}

fn notify_running(opts: &Opts) -> Notified {
    let instance = opts.get("instance").unwrap_or(DEFAULT_ID);
    match notify_reload(instance, "reload-reminders") {
        ReloadStatus::Reloaded => Notified::Reloaded,
        ReloadStatus::NotRunning => Notified::NotRunning,
        ReloadStatus::NoAnswer(e) | ReloadStatus::Failed(e) => Notified::Failed(e),
    }
}

fn note_notify(mut value: Value, notified: &Notified) -> (Value, String) {
    value["notified"] = json!(notified.as_str());
    if let Notified::Failed(e) = notified {
        value["notify_error"] = json!(e);
    }
    (value, notified.hint())
}

/// 将单条提醒序列化为向后兼容的 JSON（保留既有 5 字段并补充 `mode` 与结构化字段）。
pub fn entry_to_json(e: &ReminderEntry) -> Value {
    let mut obj = json!({
        "id": e.id,
        "text": e.text,
        "every_ms": e.every_ms,
        "from": e.from,
        "to": e.to,
    });
    match e.schedule() {
        ReminderSchedule::Interval { every_ms, .. } => {
            obj["mode"] = json!("interval");
            obj["every_minutes"] = json!(every_ms / 60_000);
        }
        ReminderSchedule::Daily { at_secs } => {
            obj["mode"] = json!("daily");
            obj["at"] = json!(reminders::format_clock(at_secs));
        }
        ReminderSchedule::Once { at_unix_ms, done } => {
            obj["mode"] = json!("once");
            obj["at_unix_ms"] = json!(at_unix_ms);
            obj["label"] = json!(once_label(e));
            obj["fired"] = json!(done);
        }
    }
    obj
}

fn once_label(e: &ReminderEntry) -> String {
    e.from
        .as_deref()
        .and_then(|f| f.strip_prefix("once:"))
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| format!("unix:{}", e.every_ms))
}

/// 将提醒列表格式化为 `--json` 负载（兼容原有结构）。
pub fn format_list_json(entries: &[ReminderEntry]) -> Value {
    json!({
        "ok": true,
        "reminders": entries.iter().map(entry_to_json).collect::<Vec<_>>(),
    })
}

/// 将提醒列表格式化为人类可读文本，清晰区分周期 / 每天定点 / 单次定点。
pub fn format_list_human(entries: &[ReminderEntry]) -> String {
    if entries.is_empty() {
        return "还没有手动提醒。用 voocat reminder add --text 话 --every 45m 加一条。".to_string();
    }
    entries
        .iter()
        .map(format_entry_human)
        .collect::<Vec<_>>()
        .join("\n")
}

fn format_entry_human(e: &ReminderEntry) -> String {
    match e.schedule() {
        ReminderSchedule::Interval { every_ms, .. } => {
            let window = match (e.from.as_deref(), e.to.as_deref()) {
                (Some(from), Some(to)) => format!("  限 {from} 到 {to}"),
                _ => String::new(),
            };
            format!(
                "{}  每 {} 分钟  {}{window}",
                e.id,
                every_ms / 60_000,
                e.text
            )
        }
        ReminderSchedule::Daily { at_secs } => {
            format!(
                "{}  每天 {}  {}",
                e.id,
                reminders::format_clock(at_secs),
                e.text
            )
        }
        ReminderSchedule::Once { done, .. } => {
            let state = if done { "已触发" } else { "待触发" };
            format!("{}  单次 {}（{state}）  {}", e.id, once_label(e), e.text)
        }
    }
}

pub fn list(_opts: &Opts, json: bool) -> io::Result<i32> {
    let entries = reminders::load(&reminders_path()?)?;
    let value = format_list_json(&entries);
    finish(Ok(value), json, |_| format_list_human(&entries))
}

/// 解析三模式调度参数（`--every`、`--daily HH:MM`、`--in <时长>`、`--once <时长或时间点>`），
/// 保持既有 `--every [--from --to]` 行为 100% 向后兼容。
pub fn parse_schedule_from_opts(opts: &Opts, now_ms: u64) -> io::Result<AddSchedule> {
    let (every, daily, once_in, once_at) = (
        opts.get("every"),
        opts.get("daily"),
        opts.get("in"),
        opts.get("once"),
    );
    let (from_raw, to_raw) = (opts.get("from"), opts.get("to"));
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
        return Ok(AddSchedule::Daily {
            clock: parse_daily_clock(daily)?,
        });
    }
    if let Some(raw_in) = once_in {
        let (at_unix_ms, label) = parse_once_in(raw_in, now_ms)?;
        return Ok(AddSchedule::Once { at_unix_ms, label });
    }
    let (at_unix_ms, label) = parse_once_spec(once_at.expect("mode_count == 1"), now_ms)?;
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

/// 解析单次提醒时间点：支持相对时长（`+15m`/`15m`）、`YYYY-MM-DD HH:MM`（UTC）或毫秒时间戳。
pub fn parse_once_spec(raw: &str, now_ms: u64) -> io::Result<(u64, String)> {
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
        let ts = parse_ymd_hm_utc(date_part.trim(), time_part.trim()).ok_or_else(|| {
            bad_input(format!(
                "--once 的日期时间格式不对：{raw}，应为 YYYY-MM-DD HH:MM"
            ))
        })?;
        return Ok((ts, format!("{} {}", date_part.trim(), time_part.trim())));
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

fn parse_ymd_hm_utc(date: &str, time: &str) -> Option<u64> {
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
    let time_secs = u64::from(reminders::parse_clock(time)?);
    let y = year - i64::from(month <= 2);
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let m = i64::from(month);
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + i64::from(day) - 1;
    let days = era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468;
    (days >= 0).then(|| {
        (days as u64)
            .checked_mul(86_400)?
            .checked_add(time_secs)?
            .checked_mul(1_000)
    })?
}

fn validate_text(raw: &str) -> io::Result<String> {
    let text = reminders::clean_text(raw);
    if text.is_empty() {
        return Err(bad_input("--text 不能是空的"));
    }
    if text.chars().count() > reminders::MAX_TEXT_CHARS {
        return Err(bad_input(format!(
            "--text 太长了，最多 {} 个字",
            reminders::MAX_TEXT_CHARS
        )));
    }
    Ok(text)
}

/// 按给定三模式调度加一条提醒并原子落盘（供命令行与下轮 `cli.rs` 接线共用）。
pub fn add_with_schedule(
    path: &Path,
    raw_text: &str,
    schedule: AddSchedule,
) -> io::Result<ReminderEntry> {
    let text = validate_text(raw_text)?;
    reminders::update(path, |entries| {
        let id = reminders::fresh_id(entries);
        let entry = match schedule {
            AddSchedule::Interval { every_ms, from, to } => ReminderEntry {
                id,
                text,
                every_ms,
                from,
                to,
            },
            AddSchedule::Daily { clock } => ReminderEntry::new_daily(id, text, clock),
            AddSchedule::Once { at_unix_ms, label } => {
                ReminderEntry::new_once(id, text, at_unix_ms, label, false)
            }
        };
        entries.push(entry.clone());
        Ok(entry)
    })
}

pub fn add(opts: &Opts, json: bool) -> io::Result<i32> {
    let raw = opts
        .get("text")
        .ok_or_else(|| bad_input("reminder add 需要 --text"))?;
    let text = validate_text(raw)?;
    let schedule = parse_schedule_from_opts(opts, now_unix_ms())?;
    let entry = add_with_schedule(&reminders_path()?, &text, schedule)?;
    let id = entry.id.clone();
    let desc = match entry.schedule() {
        ReminderSchedule::Interval { every_ms, .. } => format!("每 {} 分钟", every_ms / 60_000),
        ReminderSchedule::Daily { at_secs } => format!("每天 {}", reminders::format_clock(at_secs)),
        ReminderSchedule::Once { .. } => format!("单次 {}", once_label(&entry)),
    };
    let notified = notify_running(opts);
    let (value, hint) = note_notify(
        json!({"ok": true, "added": entry_to_json(&entry)}),
        &notified,
    );
    finish(Ok(value), json, |_| {
        format!("已加提醒 {id}：{text}，{desc}{hint}")
    })
}

fn remove_entry(path: &Path, id: &str) -> io::Result<bool> {
    reminders::update(path, |entries| {
        let before = entries.len();
        entries.retain(|e| e.id != id);
        Ok(entries.len() != before)
    })
}

pub fn remove(opts: &Opts, json: bool) -> io::Result<i32> {
    let id = opts
        .get("id")
        .ok_or_else(|| bad_input("reminder remove 需要 --id，是提醒编号，形如 r123"))?;
    if !id.starts_with('r') {
        return Err(bad_input(format!(
            "--id 是提醒编号，形如 r123，不是实例：{id}；要选实例用 --instance"
        )));
    }
    if !remove_entry(&reminders_path()?, id)? {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("没有编号为 {id} 的提醒"),
        ));
    }
    let notified = notify_running(opts);
    let (value, hint) = note_notify(json!({"ok": true, "removed": id}), &notified);
    finish(Ok(value), json, |_| format!("已删提醒 {id}{hint}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL_OPTS: &[&str] = &[
        "text", "every", "from", "to", "daily", "in", "once", "instance",
    ];

    #[test]
    fn notify_result_is_spelled_out() {
        let (value, hint) = note_notify(json!({"ok": true}), &Notified::NotRunning);
        assert_eq!(value["notified"], "not_running");
        assert!(value.get("notify_error").is_none() && hint.contains("没在跑"));
        let (value, hint) = note_notify(json!({"ok": true}), &Notified::Failed("超时".into()));
        assert_eq!(value["notified"], "failed");
        assert_eq!(value["notify_error"], "超时");
        assert!(hint.contains("超时") && hint.contains("重启实例"));
        let (_, hint) = note_notify(json!({}), &Notified::Reloaded);
        assert!(hint.contains("已重读"));
    }

    #[test]
    fn add_rejects_empty_overlong_and_invalid_time_formats() {
        let call = |args: &[&str]| add(&Opts::parse(args, ALL_OPTS, &[]).unwrap(), false);
        assert_eq!(
            call(&["--text", "", "--every", "45m"]).unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
        assert!(
            call(&["--text", " \n\u{1} ", "--every", "45m"])
                .unwrap_err()
                .to_string()
                .contains("空的")
        );
        let long = "长".repeat(reminders::MAX_TEXT_CHARS + 1);
        assert!(
            call(&["--text", &long, "--every", "45m"])
                .unwrap_err()
                .to_string()
                .contains("太长")
        );
        for bad in [
            vec!["--daily", "25:00"],
            vec!["--daily", "9:99"],
            vec!["--in", "0m"],
            vec!["--once", "2026-02-30 12:00"],
            vec!["--once", "not-a-time"],
            vec!["--every", "30m", "--daily", "09:00"],
            vec!["--daily", "09:00", "--from", "08:00", "--to", "18:00"],
        ] {
            let opts = Opts::parse(&bad, ALL_OPTS, &[]).unwrap();
            let err = parse_schedule_from_opts(&opts, 1_700_000_000_000).unwrap_err();
            assert_eq!(err.kind(), io::ErrorKind::InvalidInput, "{bad:?} -> {err}");
        }
    }

    #[test]
    fn three_modes_add_and_list_json_and_human_round_trip() {
        let dir =
            std::env::temp_dir().join(format!("voocat-reminder-3mode-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("reminders.json");
        let base_now = 1_700_000_000_000u64;
        let parse = |args: &[&str]| {
            parse_schedule_from_opts(&Opts::parse(args, ALL_OPTS, &[]).unwrap(), base_now).unwrap()
        };

        let e1 = add_with_schedule(
            &path,
            "看看远处",
            parse(&["--every", "45m", "--from", "9:00", "--to", "18:00"]),
        )
        .unwrap();
        let e2 = add_with_schedule(&path, "早安拉伸", parse(&["--daily", "9:30"])).unwrap();
        let e3 = add_with_schedule(&path, "取快递", parse(&["--in", "15m"])).unwrap();
        let e4 = add_with_schedule(&path, "周会", parse(&["--once", "2026-12-20 14:30"])).unwrap();
        reminders::update(&path, |entries| {
            entries.push(ReminderEntry::new_once(
                "r99999".into(),
                "已过会议".into(),
                base_now,
                "10:00".into(),
                true,
            ));
            Ok(())
        })
        .unwrap();

        let loaded = reminders::load(&path).unwrap();
        assert_eq!(loaded.len(), 5);
        assert_eq!(
            [&loaded[0].id, &loaded[1].id, &loaded[2].id, &loaded[3].id],
            [&e1.id, &e2.id, &e3.id, &e4.id]
        );

        let list_json = format_list_json(&loaded);
        let arr = list_json["reminders"].as_array().unwrap();
        assert_eq!(arr[0]["mode"], "interval");
        assert_eq!(arr[0]["every_ms"], 45 * 60_000);
        assert_eq!(arr[0]["every_minutes"], 45);
        assert_eq!(arr[0]["from"], "9:00");
        assert_eq!(arr[1]["mode"], "daily");
        assert_eq!(arr[1]["at"], "09:30");
        assert_eq!(arr[2]["mode"], "once");
        assert_eq!(arr[2]["at_unix_ms"], base_now + 15 * 60_000);
        assert_eq!(arr[2]["fired"], false);
        assert_eq!(arr[3]["label"], "2026-12-20 14:30");
        assert_eq!(arr[4]["fired"], true);

        let human = format_list_human(&loaded);
        assert!(
            human.contains("每 45 分钟") && human.contains("限 9:00 到 18:00"),
            "{human}"
        );
        assert!(
            human.contains("每天 09:30") && human.contains("早安拉伸"),
            "{human}"
        );
        assert!(human.contains("单次 15分钟后（待触发）"), "{human}");
        assert!(human.contains("单次 2026-12-20 14:30（待触发）"), "{human}");
        assert!(human.contains("单次 10:00（已触发）"), "{human}");

        assert!(remove_entry(&path, &e1.id).unwrap());
        assert!(!remove_entry(&path, &e1.id).unwrap());
        assert_eq!(reminders::load(&path).unwrap().len(), 4);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
