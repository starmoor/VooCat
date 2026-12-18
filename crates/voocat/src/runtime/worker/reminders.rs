//! 后台线程提醒落盘辅助：在跨进程文件锁内完成新增、确认、触发基线记录与按编号删除。

use std::{io, path::Path};

use whisker_core::time::LocalDay;

use super::{ReminderDraft, ReminderDraftSchedule};

/// 读、改、写都在锁里，与命令行 `reminder add` 排队。编号由 `fresh_id` 在锁里看着盘上的表来定。
pub(super) fn add_reminder(path: &Path, draft: &ReminderDraft) -> Result<String, String> {
    add_reminder_at(path, draft, crate::crash::unix_ms_now())
}

/// 在给定当前时间下新增提醒并顺手清理超期 `once:done` 条目（先清理再追加，避免过期条目占满上限）。
pub(super) fn add_reminder_at(
    path: &Path,
    draft: &ReminderDraft,
    now_unix_ms: u64,
) -> Result<String, String> {
    crate::reminders::update(path, |entries| {
        let _ = crate::reminders::prune_done_once(entries, now_unix_ms);
        let id = crate::reminders::fresh_id(entries);
        let entry = match &draft.schedule {
            ReminderDraftSchedule::Interval {
                every_minutes,
                from,
                to,
            } => crate::reminders::ReminderEntry::new_interval(
                id.clone(),
                draft.text.clone(),
                every_minutes.saturating_mul(60_000),
                from.map(crate::reminders::format_clock),
                to.map(crate::reminders::format_clock),
            ),
            ReminderDraftSchedule::Daily { at_hhmm, weekdays } => {
                crate::reminders::ReminderEntry::new_daily(
                    id.clone(),
                    draft.text.clone(),
                    at_hhmm.clone(),
                )
                .with_weekdays(weekdays.clone())
            }
            ReminderDraftSchedule::Once { label, at_unix_ms } => {
                crate::reminders::ReminderEntry::new_once(
                    id.clone(),
                    draft.text.clone(),
                    *at_unix_ms,
                    label.clone(),
                    false,
                )
            }
        };
        entries.push(entry);
        Ok::<_, io::Error>(id)
    })
    .map_err(|e| e.to_string())
}

pub(super) fn ack_reminder_file(
    path: &Path,
    id: &str,
    now_unix_ms: u64,
    local_day: LocalDay,
) -> Result<bool, String> {
    crate::reminders::update(path, |entries| {
        let mut changed = false;
        let day_str = crate::reminders::format_local_day(local_day);
        if let Some(entry) = entries.iter_mut().find(|e| e.id == id) {
            if entry.to.as_deref() == Some("once") {
                entry.to = Some("once:done".to_string());
                entry.done_at_ms = Some(now_unix_ms);
                changed = true;
            }
            if entry.snooze_until_ms.take().is_some() {
                changed = true;
            }
            if entry.last_fired_ms != Some(now_unix_ms) {
                entry.last_fired_ms = Some(now_unix_ms);
                changed = true;
            }
            if entry.last_fired_day.as_deref() != Some(day_str.as_str()) {
                entry.last_fired_day = Some(day_str);
                changed = true;
            }
        }
        changed |= crate::reminders::prune_done_once(entries, now_unix_ms);
        Ok::<_, io::Error>(changed)
    })
    .map_err(|e| e.to_string())
}

pub(super) fn mark_reminder_fired_file(
    path: &Path,
    id: &str,
    fired_ms: u64,
    fired_day: LocalDay,
    now_unix_ms: u64,
) -> Result<bool, String> {
    crate::reminders::update(path, |entries| {
        let mut changed = false;
        let day_str = crate::reminders::format_local_day(fired_day);
        if let Some(entry) = entries.iter_mut().find(|e| e.id == id) {
            if entry.last_fired_ms != Some(fired_ms) {
                entry.last_fired_ms = Some(fired_ms);
                changed = true;
            }
            if entry.last_fired_day.as_deref() != Some(day_str.as_str()) {
                entry.last_fired_day = Some(day_str);
                changed = true;
            }
        }
        changed |= crate::reminders::prune_done_once(entries, now_unix_ms);
        Ok::<_, io::Error>(changed)
    })
    .map_err(|e| e.to_string())
}

/// 在锁内按精确编号移除一条提醒，返回是否确实删除了条目。
pub(super) fn remove_reminder_file(path: &Path, id: &str) -> Result<bool, String> {
    crate::reminders::update(path, |entries| {
        let before = entries.len();
        entries.retain(|e| e.id != id);
        Ok::<_, io::Error>(entries.len() != before)
    })
    .map_err(|e| e.to_string())
}

/// 在跨进程文件锁内原子写入稍后提醒截止时刻；未找到、已 `once:done` 或时间无效时返回 `false`。
pub(super) fn snooze_reminder_file(
    path: &Path,
    id: &str,
    snooze_until_ms: u64,
) -> Result<bool, String> {
    if snooze_until_ms == 0 {
        return Ok(false);
    }
    crate::reminders::update(path, |entries| {
        let Some(entry) = entries.iter_mut().find(|e| e.id == id) else {
            return Ok::<_, io::Error>(false);
        };
        if entry.to.as_deref() == Some("once:done") {
            return Ok(false);
        }
        if entry.snooze_until_ms == Some(snooze_until_ms) {
            return Ok(false);
        }
        entry.snooze_until_ms = Some(snooze_until_ms);
        Ok(true)
    })
    .map_err(|e| e.to_string())
}
