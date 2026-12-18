//! reminder：手动定时提醒的增删查、启停与清理，支持周期（Interval）、每天/按周定点（Daily）与单次定点（Once）。
//! 改完提醒正在跑的实例重读一遍，没在跑也不报错。
//! 子模块导航：输出格式化与通知状态 `format`、三模式调度参数解析 `schedule`、子命令单测 `tests`。

use std::{
    io,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

use serde_json::{Value, json};
use whisker_core::{mind::ReminderSchedule, paths::AppDirs, time::UnixMs};

use crate::{
    cli::Opts,
    commands::{
        control::{DEFAULT_ID, ReloadStatus, notify_reload},
        default_platform,
    },
    reminders::{self, ReminderEntry},
};

mod format;
mod schedule;

use format::{Notified, finish, note_notify};
pub use format::{entry_to_json, format_list_human_at, format_list_json_at};
pub use schedule::{AddSchedule, parse_once_spec, parse_schedule_from_opts};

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

fn local_offset_secs(unix_ms: u64) -> i32 {
    default_platform().local_offset_secs(UnixMs(unix_ms))
}

fn notify_running(opts: &Opts) -> Notified {
    let instance = opts.get("instance").unwrap_or(DEFAULT_ID);
    match notify_reload(instance, "reload-reminders") {
        ReloadStatus::Reloaded => Notified::Reloaded,
        ReloadStatus::NotRunning => Notified::NotRunning,
        ReloadStatus::NoAnswer(e) | ReloadStatus::Failed(e) => Notified::Failed(e),
    }
}

pub fn list(_opts: &Opts, json: bool) -> io::Result<i32> {
    let entries = reminders::load(&reminders_path()?)?;
    let now_ms = now_unix_ms();
    let offset_secs = local_offset_secs(now_ms);
    let value = format_list_json_at(&entries, now_ms, offset_secs);
    finish(Ok(value), json, |_| {
        format_list_human_at(&entries, now_ms, offset_secs)
    })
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
            AddSchedule::Interval { every_ms, from, to } => {
                ReminderEntry::new_interval(id, text, every_ms, from, to)
            }
            AddSchedule::Daily { clock, weekdays } => {
                ReminderEntry::new_daily(id, text, clock).with_weekdays(weekdays)
            }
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
    let now_ms = now_unix_ms();
    let offset_secs = local_offset_secs(now_ms);
    let schedule = parse_schedule_from_opts(opts, now_ms, offset_secs)?;
    let entry = add_with_schedule(&reminders_path()?, &text, schedule)?;
    let id = entry.id.clone();
    let desc = match entry.schedule() {
        ReminderSchedule::Interval { every_ms, .. } => format!("每 {} 分钟", every_ms / 60_000),
        ReminderSchedule::Daily { at_secs } => {
            let repeat = reminders::format_weekdays(entry.weekdays.as_deref().unwrap_or(&[]));
            format!("{repeat} {}", reminders::format_clock(at_secs))
        }
        ReminderSchedule::Once { at_unix_ms, .. } => {
            format!(
                "单次 {}",
                reminders::format_once_label(at_unix_ms, now_ms, offset_secs)
            )
        }
    };
    let notified = notify_running(opts);
    let (value, hint) = note_notify(
        json!({"ok": true, "added": entry_to_json(&entry, now_ms, offset_secs)}),
        &notified,
    );
    finish(Ok(value), json, |_| {
        format!("已加提醒 {id}：{text}，{desc}{hint}")
    })
}

fn require_reminder_id<'a>(opts: &'a Opts, sub: &str) -> io::Result<&'a str> {
    let id = opts
        .get("id")
        .ok_or_else(|| bad_input(format!("reminder {sub} 需要 --id，是提醒编号，形如 r123")))?;
    if !id.starts_with('r') {
        return Err(bad_input(format!(
            "--id 是提醒编号，形如 r123，不是实例：{id}；要选实例用 --instance"
        )));
    }
    Ok(id)
}

fn remove_entry(path: &Path, id: &str) -> io::Result<bool> {
    reminders::update(path, |entries| {
        let before = entries.len();
        entries.retain(|e| e.id != id);
        Ok(entries.len() != before)
    })
}

pub fn remove(opts: &Opts, json: bool) -> io::Result<i32> {
    let id = require_reminder_id(opts, "remove")?;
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

fn set_entry_enabled(path: &Path, id: &str, enabled: bool) -> io::Result<Option<bool>> {
    reminders::update(path, |entries| {
        let Some(entry) = entries.iter_mut().find(|e| e.id == id) else {
            return Ok(None);
        };
        let changed = entry.enabled != enabled;
        entry.enabled = enabled;
        Ok(Some(changed))
    })
}

fn build_toggle_response(
    id: &str,
    enabled: bool,
    changed: bool,
    notify: impl FnOnce() -> Notified,
) -> (Value, String) {
    let notified = if changed { notify() } else { Notified::Skipped };
    let (value, hint) = note_notify(
        json!({"ok": true, "id": id, "enabled": enabled, "changed": changed}),
        &notified,
    );
    let verb = if enabled { "启用" } else { "停用" };
    let summary = if changed {
        format!("已{verb}提醒 {id}{hint}")
    } else {
        format!("提醒 {id} 原本已是{verb}状态")
    };
    (value, summary)
}

fn toggle_enabled(opts: &Opts, json: bool, enabled: bool) -> io::Result<i32> {
    let sub = if enabled { "enable" } else { "disable" };
    let id = require_reminder_id(opts, sub)?;
    let Some(changed) = set_entry_enabled(&reminders_path()?, id, enabled)? else {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("没有编号为 {id} 的提醒"),
        ));
    };
    let (value, summary) = build_toggle_response(id, enabled, changed, || notify_running(opts));
    finish(Ok(value), json, |_| summary.clone())
}

pub fn enable(opts: &Opts, json: bool) -> io::Result<i32> {
    toggle_enabled(opts, json, true)
}

pub fn disable(opts: &Opts, json: bool) -> io::Result<i32> {
    toggle_enabled(opts, json, false)
}

fn prune_entries(path: &Path, all_done: bool, now_unix_ms: u64) -> io::Result<usize> {
    reminders::update(path, |entries| {
        let before = entries.len();
        if all_done {
            entries.retain(|e| e.to.as_deref() != Some("once:done"));
        } else {
            let _ = reminders::prune_done_once(entries, now_unix_ms);
        }
        Ok(before.saturating_sub(entries.len()))
    })
}

fn build_prune_response(
    removed: usize,
    all_done: bool,
    notify: impl FnOnce() -> Notified,
) -> (Value, String) {
    let notified = if removed > 0 {
        notify()
    } else {
        Notified::Skipped
    };
    let (value, hint) = note_notify(
        json!({"ok": true, "removed": removed, "all_done": all_done}),
        &notified,
    );
    let summary = if removed == 0 {
        "没有需要清理的已完成单次提醒".to_string()
    } else {
        format!("已清理 {removed} 条已完成单次提醒{hint}")
    };
    (value, summary)
}

pub fn prune(opts: &Opts, json: bool) -> io::Result<i32> {
    let all_done = opts.has("all-done");
    let removed = prune_entries(&reminders_path()?, all_done, now_unix_ms())?;
    let (value, summary) = build_prune_response(removed, all_done, || notify_running(opts));
    finish(Ok(value), json, |_| summary.clone())
}

#[cfg(test)]
mod tests;
