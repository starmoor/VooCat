//! 手动定时提醒：存成 JSON。命令行与实例里的大模型都会改它，改动一律在跨进程锁里读、改、写，不互相盖。
//! 这里带的跨进程文件锁是通用的，`voocat mod import` 也拿它排队。
//!
//! 子模块导航：星期解析与动态标签 `format`、跨进程文件锁 `lock`、日期时刻解析与文本清洗 `parse`、JSON 表读写与清理 `store`。

use serde::{Deserialize, Serialize};
use whisker_core::mind::{Reminder, ReminderSchedule};
#[cfg(test)]
use whisker_core::time::LocalDay;

mod format;
mod lock;
mod parse;
mod store;
pub use format::{format_once_label, format_weekdays, normalize_weekdays, parse_weekdays};
#[cfg(test)]
pub(crate) use lock::LOCK_STALE_AFTER;
pub(crate) use lock::{LOCK_WAIT, acquire_lock};
use parse::clamp_text;
pub use parse::{
    clean_text, format_clock, format_local_day, parse_clock, parse_duration, parse_local_day,
};
#[cfg(test)]
use std::{
    io,
    path::PathBuf,
    thread,
    time::{Duration, SystemTime},
};
#[cfg(test)]
use store::write;
pub use store::{fresh_id, load, prune_done_once, update};

/// 提醒话的上限，字数。气泡只放得下几十个字，再长在列表里也读不完。
pub const MAX_TEXT_CHARS: usize = 100;
/// 提醒表的条数上限。实例里的大模型与 mod 都能往里加，不封顶的话一个 mod 每分钟能加几十条，表只增不减，
/// 每一拍心思都要把整张表过一遍。
pub const MAX_REMINDERS: usize = 200;
/// 已确认的单次定点提醒（`once:done`）在落盘维护时的保留时长（7 天）。
pub const DONE_ONCE_RETENTION_MS: u64 = 7 * 86_400_000;

/// 存盘用的一条提醒（基础 5 字段与旧版 `reminders.json` 100% 向后兼容；新增状态字段均为可选且为空时省略）。
/// - 周期：`every_ms = N * 60_000`，`from`/`to` 为可选 `HH:MM` 时间窗；
/// - 每天定点：`every_ms = 86_400_000`，`from = Some("daily:HH:MM")`，`to = Some("daily")`；
/// - 单次定点：`every_ms = at_unix_ms`，`from = Some("once:<标签>")`，`to = Some("once" | "once:done")`。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReminderEntry {
    pub id: String,
    pub text: String,
    /// 周期模式为间隔毫秒；单次定点模式为目标 `at_unix_ms`；每天定点为 1 天毫秒。
    pub every_ms: u64,
    /// 周期模式为起始时刻；每天定点为 `daily:HH:MM`；单次定点为 `once:<标签>`。
    pub from: Option<String>,
    /// 周期模式为结束时刻；每天定点为 `daily`；单次定点为 `once` / `once:done`。
    pub to: Option<String>,
    /// 上次触发的 Unix 毫秒时间戳（可选，仅在已触发/建基线后写入）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_fired_ms: Option<u64>,
    /// 上次触发的本地日期 `YYYY-MM-DD`（用于每天定点跨重启同日去重）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_fired_day: Option<String>,
    /// 单次定点确认完成的 Unix 毫秒时间戳（用于 7 天自动清理）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub done_at_ms: Option<u64>,
    /// 稍后提醒到期 Unix 毫秒时间戳。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snooze_until_ms: Option<u64>,
    /// 是否启用该提醒；缺省为 `true`，为 `true` 时序列化省略以兼容旧版 JSON。
    #[serde(default = "default_true", skip_serializing_if = "is_true")]
    pub enabled: bool,
    /// 可选重复星期列表（ISO `1..=7`，`1` = 周一、`7` = 周日），仅对 `daily` 生效。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weekdays: Option<Vec<u8>>,
}

fn default_true() -> bool {
    true
}

fn is_true(v: &bool) -> bool {
    *v
}

impl ReminderEntry {
    /// 构造周期提醒条目（新增可选状态字段默认为 `None`）。
    pub fn new_interval(
        id: String,
        text: String,
        every_ms: u64,
        from: Option<String>,
        to: Option<String>,
    ) -> Self {
        Self {
            id,
            text,
            every_ms,
            from,
            to,
            last_fired_ms: None,
            last_fired_day: None,
            done_at_ms: None,
            snooze_until_ms: None,
            enabled: true,
            weekdays: None,
        }
    }

    /// 构造每天定点提醒条目。
    pub fn new_daily(id: String, text: String, clock: String) -> Self {
        Self {
            id,
            text,
            every_ms: 86_400_000,
            from: Some(format!("daily:{clock}")),
            to: Some("daily".to_string()),
            last_fired_ms: None,
            last_fired_day: None,
            done_at_ms: None,
            snooze_until_ms: None,
            enabled: true,
            weekdays: None,
        }
    }

    /// 构造单次定点提醒条目。
    pub fn new_once(id: String, text: String, at_unix_ms: u64, label: String, done: bool) -> Self {
        Self {
            id,
            text,
            every_ms: at_unix_ms.max(1),
            from: Some(format!("once:{label}")),
            to: Some(if done { "once:done" } else { "once" }.to_string()),
            last_fired_ms: None,
            last_fired_day: None,
            done_at_ms: None,
            snooze_until_ms: None,
            enabled: true,
            weekdays: None,
        }
    }

    /// 附加并规范化重复星期列表（仅保留 `1..=7`，排序去重，为空置 `None`）。
    pub fn with_weekdays(mut self, weekdays: Option<Vec<u8>>) -> Self {
        self.weekdays = weekdays.as_deref().and_then(normalize_weekdays);
        self
    }

    /// 解析当前条目的调度模式。
    pub fn schedule(&self) -> ReminderSchedule {
        if let (Some(f), Some(t)) = (self.from.as_deref(), self.to.as_deref()) {
            if let Some(clock) = f.strip_prefix("daily:")
                && t == "daily"
                && let Some(at_secs) = parse_clock(clock)
            {
                return ReminderSchedule::Daily { at_secs };
            }
            if f.starts_with("once:") && (t == "once" || t == "once:done") {
                return ReminderSchedule::Once {
                    at_unix_ms: self.every_ms,
                    done: t == "once:done",
                };
            }
        }
        ReminderSchedule::Interval {
            every_ms: self.every_ms,
            from_secs: self.from.as_deref().and_then(parse_clock).unwrap_or(0),
            to_secs: self.to.as_deref().and_then(parse_clock).unwrap_or(0),
        }
    }

    /// 生成供 `ReminderView::window` 使用的展示编码字符串。
    pub fn view_window(&self) -> Option<String> {
        if let (Some(f), Some(t)) = (self.from.as_deref(), self.to.as_deref()) {
            if f.starts_with("daily:") && t == "daily" {
                return Some(f.to_string());
            }
            if let Some(label) = f.strip_prefix("once:") {
                if t == "once:done" {
                    return Some(format!("once-done:{label}"));
                }
                if t == "once" {
                    return Some(format!("once:{label}"));
                }
            }
            return Some(format!("{f}-{t}"));
        }
        None
    }

    /// 按给定本地时刻与时区偏移生成 `ReminderView::window`：单次提醒用 `format_once_label` 动态生成标签。
    pub fn view_window_at(&self, now_unix_ms: u64, offset_secs: i32) -> Option<String> {
        if let (Some(f), Some(t)) = (self.from.as_deref(), self.to.as_deref())
            && f.starts_with("once:")
            && (t == "once" || t == "once:done")
        {
            let label = format_once_label(self.every_ms, now_unix_ms, offset_secs);
            return Some(if t == "once:done" {
                format!("once-done:{label}")
            } else {
                format!("once:{label}")
            });
        }
        self.view_window()
    }

    pub fn to_reminder(&self) -> Reminder {
        Reminder::with_schedule(self.id.clone(), self.text.clone(), self.schedule())
            .with_state(
                self.last_fired_ms,
                self.last_fired_day.as_deref().and_then(parse_local_day),
            )
            .with_enabled(self.enabled)
            .with_weekdays(self.weekdays.as_deref())
            .with_snooze_until(self.snooze_until_ms)
    }
}

#[cfg(test)]
mod tests;
