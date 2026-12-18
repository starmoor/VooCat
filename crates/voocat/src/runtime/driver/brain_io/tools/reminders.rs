//! 大模型定时提醒工具（set_reminder / list_reminders / cancel_reminder）与绝对时间点解析。

use super::super::*;

/// 解析 `set_reminder.at` 单次绝对时间点：支持 `YYYY-MM-DD HH:MM`（按本地时区）或当天 `HH:MM`（今日已过则顺延明日）。
pub(in super::super) fn parse_at_spec(
    raw: &str,
    now_ms: u64,
    offset_secs: i32,
) -> Result<(u64, String), String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("at 不能为空，应为 YYYY-MM-DD HH:MM 或 09:30".into());
    }
    if trimmed.contains([' ', 'T']) {
        return crate::commands::reminder::parse_once_spec(trimmed, now_ms, offset_secs)
            .map_err(|_| format!("at 格式不对：{raw}，应为 YYYY-MM-DD HH:MM 或 09:30"));
    }
    let Some(target_secs) = crate::reminders::parse_clock(trimmed) else {
        return Err(format!(
            "at 格式不对：{raw}，应为 YYYY-MM-DD HH:MM 或 09:30"
        ));
    };
    let (now_day, now_time) =
        whisker_core::time::local_parts(whisker_core::time::UnixMs(now_ms), offset_secs);
    let target_days = now_day.epoch_days() + i64::from(target_secs <= now_time.0);
    let utc_secs = target_days
        .checked_mul(86_400)
        .and_then(|d| d.checked_add(i64::from(target_secs)))
        .and_then(|local| local.checked_sub(i64::from(offset_secs)))
        .ok_or_else(|| "at 时间超出可表示范围".to_string())?;
    let at_unix_ms = u64::try_from(utc_secs)
        .ok()
        .and_then(|s| s.checked_mul(1_000))
        .ok_or_else(|| "at 时间超出可表示范围".to_string())?;
    Ok((at_unix_ms, crate::reminders::format_clock(target_secs)))
}

impl App {
    /// 加一条定时提醒，写盘在后台线程。参数逐个验，哪个不对说哪个。
    /// mod 的 `voocat.set_reminder` 也走这里：沙箱那边验过一遍，边界上再验一遍不亏。
    pub(in crate::runtime) fn tool_set_reminder(&mut self, args: &serde_json::Value) -> String {
        self.tool_set_reminder_outcome(args).1
    }

    pub(super) fn tool_set_reminder_outcome(&mut self, args: &serde_json::Value) -> (bool, String) {
        use crate::runtime::worker::{ReminderDraft, ReminderDraftSchedule};

        let Some(text) = args
            .get("text")
            .and_then(serde_json::Value::as_str)
            .map(crate::reminders::clean_text)
            .filter(|t| !t.is_empty())
        else {
            return (false, "没给 text".into());
        };
        // 写盘时超长的话会被截掉。这里先拦下，日志里才查得出这条提醒为什么短了一截。
        if text.chars().count() > crate::reminders::MAX_TEXT_CHARS {
            return (
                false,
                format!(
                    "text 太长了，最多 {} 个字",
                    crate::reminders::MAX_TEXT_CHARS
                ),
            );
        }

        let has = |k: &str| args.get(k).is_some_and(|v| !v.is_null());
        let (has_in, has_at, has_daily, has_every) = (
            has("in_minutes"),
            has("at"),
            has("daily_at"),
            has("every_minutes"),
        );
        let has_window = has("from") || has("to");
        let has_weekdays = has("weekdays");
        let mode_count = usize::from(has_in)
            + usize::from(has_at)
            + usize::from(has_daily)
            + usize::from(has_every);
        if mode_count > 1 {
            return (
                false,
                "in_minutes、at、daily_at、every_minutes 只能四选一".into(),
            );
        }
        if mode_count == 0 {
            return (
                false,
                "请提供 in_minutes、at、daily_at 或 every_minutes 之一".into(),
            );
        }
        if has_weekdays && !has_daily {
            return (false, "weekdays 仅能配合 daily_at 使用".into());
        }

        let schedule = if has_in {
            if has_window {
                return (false, "单次提醒不能同时设 from/to 时段".into());
            }
            let Some(mins) = args
                .get("in_minutes")
                .and_then(serde_json::Value::as_u64)
                .filter(|m| (1..=60 * 24).contains(m))
            else {
                return (false, "in_minutes 要在 1 到 1440 之间".into());
            };
            let at_unix_ms = self.clock.unix().0.saturating_add(mins * 60_000);
            let target_secs = ((u64::from(self.local_now().0) + mins * 60) % 86_400) as u32;
            ReminderDraftSchedule::Once {
                label: crate::reminders::format_clock(target_secs),
                at_unix_ms,
            }
        } else if has_at {
            if has_window {
                return (false, "单次提醒不能同时设 from/to 时段".into());
            }
            let Some(raw) = args.get("at").and_then(serde_json::Value::as_str) else {
                return (
                    false,
                    "at 应为 YYYY-MM-DD HH:MM 或 09:30 格式的字符串".into(),
                );
            };
            let now_ms = self.clock.unix().0;
            let offset_secs = self.local_offset(self.clock.mono());
            let (at_unix_ms, label) = match parse_at_spec(raw, now_ms, offset_secs) {
                Ok(parsed) => parsed,
                Err(msg) => return (false, msg),
            };
            ReminderDraftSchedule::Once { label, at_unix_ms }
        } else if has_daily {
            if has_window {
                return (false, "每天定点提醒不能同时设 from/to 时段".into());
            }
            let Some(secs) = args
                .get("daily_at")
                .and_then(serde_json::Value::as_str)
                .and_then(crate::reminders::parse_clock)
            else {
                return (false, "daily_at 不是 09:30 这样的时间".into());
            };
            let weekdays = if has_weekdays {
                let Some(raw) = args.get("weekdays").and_then(serde_json::Value::as_str) else {
                    return (
                        false,
                        "weekdays 应为字符串，如 weekdays、1,3,5 或 mon-fri".into(),
                    );
                };
                let parsed = match crate::reminders::parse_weekdays(raw) {
                    Ok(days) => days,
                    Err(err) => return (false, err.replace("--weekdays", "weekdays")),
                };
                crate::reminders::normalize_weekdays(&parsed)
            } else {
                None
            };
            ReminderDraftSchedule::Daily {
                at_hhmm: crate::reminders::format_clock(secs),
                weekdays,
            }
        } else {
            let Some(minutes) = args
                .get("every_minutes")
                .and_then(serde_json::Value::as_u64)
                .filter(|m| (1..=60 * 24).contains(m))
            else {
                return (false, "every_minutes 要在 1 到 1440 之间".into());
            };
            let clock = |key: &str| -> Result<Option<u32>, String> {
                match args.get(key).and_then(serde_json::Value::as_str) {
                    None => Ok(None),
                    Some(raw) => crate::reminders::parse_clock(raw)
                        .map(Some)
                        .ok_or_else(|| format!("{key} 不是 9:00 这样的时间")),
                }
            };
            let (from, to) = match (clock("from"), clock("to")) {
                (Ok(f), Ok(t)) if f.is_some() == t.is_some() => (f, t),
                (Err(m), _) | (_, Err(m)) => return (false, m),
                _ => return (false, "from 与 to 要一起给，形如 9:00".into()),
            };
            ReminderDraftSchedule::Interval {
                every_minutes: minutes,
                from,
                to,
            }
        };

        // 读、改、写都在锁里，与命令行 reminder add 排队，谁也不盖掉谁。编号由 fresh_id 在锁里
        // 看着盘上的表来定：等锁最多 3 秒，放到后台线程，写好了 `poll_worker` 收尾。
        let draft = ReminderDraft { text, schedule };
        match self.worker.as_ref() {
            Some(worker) if worker.add_reminder(self.reminders_path.clone(), draft) => {
                (true, "提醒在后台写，写好了会重读提醒表".into())
            }
            _ => (false, "后台线程不在，提醒没写".into()),
        }
    }

    pub(super) fn tool_list_reminders_outcome(&self, args: &serde_json::Value) -> (bool, String) {
        const LIST_TOOL_CAP: usize = 30;
        let include_done = args
            .get("include_done")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false);
        let entries = match crate::reminders::load(&self.reminders_path) {
            Ok(entries) => entries,
            Err(e) => return (false, format!("读提醒表失败：{e}")),
        };
        let is_done = |e: &crate::reminders::ReminderEntry| {
            matches!(
                e.schedule(),
                whisker_core::mind::ReminderSchedule::Once { done: true, .. }
            )
        };
        let filtered: Vec<_> = entries
            .iter()
            .filter(|e| include_done || !is_done(e))
            .collect();
        if filtered.is_empty() {
            return if !entries.is_empty() && !include_done {
                (
                    true,
                    format!("当前没有待触发提醒（另有 {} 条已完成）", entries.len()),
                )
            } else {
                (true, "当前没有任何提醒".into())
            };
        }
        let now_ms = self.clock.unix().0;
        let offset_secs = self.local_offset(self.clock.mono());
        let total = filtered.len();
        let items: Vec<String> = filtered
            .into_iter()
            .take(LIST_TOOL_CAP)
            .map(|e| {
                let mut line =
                    crate::runtime::context::format_reminder_line(e, now_ms, offset_secs);
                if is_done(e) {
                    line.push_str("（已完成）");
                }
                if !e.enabled {
                    line.push_str("（已停用）");
                }
                line
            })
            .collect();
        let header = if total > LIST_TOOL_CAP {
            format!("共 {total} 条（仅显示前 {LIST_TOOL_CAP} 条）")
        } else {
            format!("共 {total} 条")
        };
        (true, format!("{header}：{}", items.join("；")))
    }

    pub(super) fn tool_cancel_reminder_outcome(
        &mut self,
        args: &serde_json::Value,
    ) -> (bool, String) {
        let Some(id) = args
            .get("id")
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            return (false, "没给提醒编号 id".into());
        };
        if !id.starts_with('r') || id.len() < 2 || id.chars().any(char::is_whitespace) {
            return (false, format!("提醒编号 id 格式不对：{id}，应形如 r1"));
        }
        match self.worker.as_ref() {
            Some(worker) if worker.remove_reminder(self.reminders_path.clone(), id.to_string()) => {
                (true, format!("正在后台取消提醒 {id}，删好了会重读提醒表"))
            }
            _ => (false, "后台线程不在，提醒没取消".into()),
        }
    }
}
