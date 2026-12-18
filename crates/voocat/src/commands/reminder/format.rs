//! 手动定时提醒 CLI 的输出格式化（JSON / 人类可读列表）与实例重读通知状态辅助。

use std::io;

use serde_json::{Value, json};
use whisker_core::mind::ReminderSchedule;

use crate::reminders::{self, ReminderEntry};

pub(super) fn finish(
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
pub(super) enum Notified {
    Reloaded,
    NotRunning,
    Skipped,
    Failed(String),
}

impl Notified {
    fn as_str(&self) -> &'static str {
        match self {
            Notified::Reloaded => "reloaded",
            Notified::NotRunning => "not_running",
            Notified::Skipped => "skipped",
            Notified::Failed(_) => "failed",
        }
    }

    fn hint(&self) -> String {
        match self {
            Notified::Reloaded => "，实例已重读".to_string(),
            Notified::NotRunning => "，实例没在跑，下次启动时读入".to_string(),
            Notified::Skipped => String::new(),
            Notified::Failed(e) => format!("，但没通知到实例：{e}，重启实例后生效"),
        }
    }
}

pub(super) fn note_notify(mut value: Value, notified: &Notified) -> (Value, String) {
    value["notified"] = json!(notified.as_str());
    if let Notified::Failed(e) = notified {
        value["notify_error"] = json!(e);
    }
    (value, notified.hint())
}

/// 将单条提醒序列化为向后兼容的 JSON（保留既有 5 字段并补充 `enabled`、`weekdays`、`when` 与 `mode`）。
pub fn entry_to_json(e: &ReminderEntry, now_ms: u64, offset_secs: i32) -> Value {
    let mut obj = json!({
        "id": e.id,
        "text": e.text,
        "every_ms": e.every_ms,
        "from": e.from,
        "to": e.to,
        "enabled": e.enabled,
        "weekdays": e.weekdays,
    });
    match e.schedule() {
        ReminderSchedule::Interval { every_ms, .. } => {
            let mins = every_ms / 60_000;
            let when = match (e.from.as_deref(), e.to.as_deref()) {
                (Some(from), Some(to)) => format!("每 {mins} 分钟 {from}-{to}"),
                _ => format!("每 {mins} 分钟"),
            };
            obj["mode"] = json!("interval");
            obj["every_minutes"] = json!(mins);
            obj["when"] = json!(when);
        }
        ReminderSchedule::Daily { at_secs } => {
            let clock = reminders::format_clock(at_secs);
            let repeat = reminders::format_weekdays(e.weekdays.as_deref().unwrap_or(&[]));
            obj["mode"] = json!("daily");
            obj["at"] = json!(clock);
            obj["when"] = json!(format!("{repeat} {clock}"));
        }
        ReminderSchedule::Once { at_unix_ms, done } => {
            obj["mode"] = json!("once");
            obj["at_unix_ms"] = json!(at_unix_ms);
            obj["label"] = json!(once_label(e));
            obj["when"] = json!(reminders::format_once_label(
                at_unix_ms,
                now_ms,
                offset_secs
            ));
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

/// 将提醒列表格式化为 `--json` 负载（兼容原有结构，单次 `when` 按给定本地时区动态生成）。
pub fn format_list_json_at(entries: &[ReminderEntry], now_ms: u64, offset_secs: i32) -> Value {
    json!({
        "ok": true,
        "reminders": entries
            .iter()
            .map(|e| entry_to_json(e, now_ms, offset_secs))
            .collect::<Vec<_>>(),
    })
}

/// 将提醒列表格式化为人类可读文本，清晰区分周期 / 每天按周定点 / 单次动态标签与停用状态。
pub fn format_list_human_at(entries: &[ReminderEntry], now_ms: u64, offset_secs: i32) -> String {
    if entries.is_empty() {
        return "还没有手动提醒。用 voocat reminder add --text 话 --every 45m 加一条。".to_string();
    }
    entries
        .iter()
        .map(|e| format_entry_human(e, now_ms, offset_secs))
        .collect::<Vec<_>>()
        .join("\n")
}

fn format_entry_human(e: &ReminderEntry, now_ms: u64, offset_secs: i32) -> String {
    let disabled = if e.enabled { "" } else { "（已停用）" };
    match e.schedule() {
        ReminderSchedule::Interval { every_ms, .. } => {
            let window = match (e.from.as_deref(), e.to.as_deref()) {
                (Some(from), Some(to)) => format!("  限 {from} 到 {to}"),
                _ => String::new(),
            };
            format!(
                "{}  每 {} 分钟  {}{window}{disabled}",
                e.id,
                every_ms / 60_000,
                e.text
            )
        }
        ReminderSchedule::Daily { at_secs } => {
            let repeat = reminders::format_weekdays(e.weekdays.as_deref().unwrap_or(&[]));
            format!(
                "{}  {repeat} {}  {}{disabled}",
                e.id,
                reminders::format_clock(at_secs),
                e.text
            )
        }
        ReminderSchedule::Once { at_unix_ms, done } => {
            let state = if done { "已触发" } else { "待触发" };
            let when = reminders::format_once_label(at_unix_ms, now_ms, offset_secs);
            format!("{}  单次 {when}（{state}）  {}{disabled}", e.id, e.text)
        }
    }
}
