//! 后台工作线程的本地提醒任务定义与同步落盘执行分发。

use std::path::PathBuf;

use whisker_core::time::LocalDay;

use super::{
    ReminderDraft, SideDone,
    reminders::{
        ack_reminder_file, add_reminder, mark_reminder_fired_file, remove_reminder_file,
        snooze_reminder_file,
    },
};

pub(super) enum Job {
    AddReminder {
        path: PathBuf,
        draft: ReminderDraft,
    },
    RemoveReminder {
        path: PathBuf,
        id: String,
    },
    AckReminder {
        path: PathBuf,
        id: String,
        now_unix_ms: u64,
        local_day: LocalDay,
    },
    MarkReminderFired {
        path: PathBuf,
        id: String,
        fired_ms: u64,
        fired_day: LocalDay,
        now_unix_ms: u64,
    },
    SnoozeReminder {
        path: PathBuf,
        id: String,
        snooze_until_ms: u64,
    },
}

/// 在专用 `voocat-worker` 线程内执行单条本地提醒写盘任务并返回结果消息。
pub(super) fn run(job: Job) -> SideDone {
    match job {
        Job::AddReminder { path, draft } => SideDone::ReminderAdded(add_reminder(&path, &draft)),
        Job::RemoveReminder { path, id } => match remove_reminder_file(&path, &id) {
            Ok(removed) => SideDone::ReminderRemoved {
                id,
                removed,
                result: Ok(()),
            },
            Err(e) => SideDone::ReminderRemoved {
                id,
                removed: false,
                result: Err(e),
            },
        },
        Job::AckReminder {
            path,
            id,
            now_unix_ms,
            local_day,
        } => match ack_reminder_file(&path, &id, now_unix_ms, local_day) {
            Ok(changed) => SideDone::ReminderUpdated {
                id,
                changed,
                result: Ok(()),
            },
            Err(e) => SideDone::ReminderUpdated {
                id,
                changed: false,
                result: Err(e),
            },
        },
        Job::MarkReminderFired {
            path,
            id,
            fired_ms,
            fired_day,
            now_unix_ms,
        } => match mark_reminder_fired_file(&path, &id, fired_ms, fired_day, now_unix_ms) {
            Ok(changed) => SideDone::ReminderUpdated {
                id,
                changed,
                result: Ok(()),
            },
            Err(e) => SideDone::ReminderUpdated {
                id,
                changed: false,
                result: Err(e),
            },
        },
        Job::SnoozeReminder {
            path,
            id,
            snooze_until_ms,
        } => match snooze_reminder_file(&path, &id, snooze_until_ms) {
            Ok(changed) => SideDone::ReminderSnoozed {
                id,
                changed,
                result: Ok(()),
            },
            Err(e) => SideDone::ReminderSnoozed {
                id,
                changed: false,
                result: Err(e),
            },
        },
    }
}
