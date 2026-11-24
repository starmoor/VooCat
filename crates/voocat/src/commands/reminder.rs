//! reminder：手动定时提醒的增删查，支持周期（Interval）、每天定点（Daily）与单次定点（Once）三种模式。
//! 改完提醒正在跑的实例重读一遍，没在跑也不报错。
//! 子模块导航：三模式调度参数解析 `schedule`、子命令单测 `tests`。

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

mod schedule;

pub use schedule::{AddSchedule, parse_schedule_from_opts};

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
mod tests;
