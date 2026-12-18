//! 后台线程：本地提醒表等锁写盘留在专用 `voocat-worker` 队列，耗时的开箱网络探活拆离到独立分离线程。
//! 提醒表的跨进程锁最多等 3 秒，开箱第四幕的探活可能等网络十来秒；拆离后主循环不僵住，退出收尾 `shutdown(2s)` 也不会被慢网探测队头阻塞。
//! 子模块导航：开箱网络探测分离通道 `probe`，提醒落盘辅助 `reminders`。

use std::{
    io,
    path::PathBuf,
    sync::mpsc::{self, Receiver, Sender},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use whisker_core::time::LocalDay;

mod probe;
mod reminders;
use reminders::{
    ack_reminder_file, add_reminder, mark_reminder_fired_file, remove_reminder_file,
    snooze_reminder_file,
};
#[cfg(test)]
use reminders::{add_reminder_at, snooze_reminder_file as snooze_reminder_at};

/// 待落盘提醒的调度方式（周期 / 每天定点 / 单次定点）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ReminderDraftSchedule {
    Interval {
        every_minutes: u64,
        /// 自零点起的秒数，要么都有要么都没有。
        from: Option<u32>,
        to: Option<u32>,
    },
    Daily {
        at_hhmm: String,
        weekdays: Option<Vec<u8>>,
    },
    Once {
        label: String,
        at_unix_ms: u64,
    },
}

/// 一条还没落盘的提醒。字段已经在主循环上验过。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ReminderDraft {
    pub text: String,
    pub schedule: ReminderDraftSchedule,
}

#[derive(Debug)]
pub(super) enum SideDone {
    /// 后台加提醒的结果，成功时带回新编号。
    ReminderAdded(Result<String, String>),
    /// 后台按编号删除提醒的结果。
    ReminderRemoved {
        id: String,
        removed: bool,
        result: Result<(), String>,
    },
    /// 后台更新提醒状态（确认/触发/7天清理）的结果。
    ReminderUpdated {
        id: String,
        changed: bool,
        result: Result<(), String>,
    },
    /// 后台写入稍后提醒截止时刻的结果。
    ReminderSnoozed {
        id: String,
        changed: bool,
        result: Result<(), String>,
    },
    /// 首次开箱第四幕探活的结果（附带请求序号防过期结果串台）。
    LlmPinged {
        req_id: u64,
        result: Result<(), whisker_llm::client::LlmError>,
    },
    /// 首次开箱第四幕后台拉取模型列表的结果（附带请求序号防过期结果串台）。
    ModelsListed {
        req_id: u64,
        result: Result<Vec<String>, String>,
    },
}

enum Job {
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

pub(super) struct Worker {
    tx: Option<Sender<Job>>,
    done_tx: Sender<SideDone>,
    rx: Receiver<SideDone>,
    handle: Option<JoinHandle<()>>,
}

impl Worker {
    pub(super) fn spawn() -> io::Result<Worker> {
        let (tx, jobs) = mpsc::channel::<Job>();
        let (done_tx, rx) = mpsc::channel::<SideDone>();
        let worker_done_tx = done_tx.clone();
        let handle = thread::Builder::new()
            .name("voocat-worker".into())
            .spawn(move || {
                for job in jobs {
                    let done = match job {
                        Job::AddReminder { path, draft } => {
                            SideDone::ReminderAdded(add_reminder(&path, &draft))
                        }
                        Job::RemoveReminder { path, id } => {
                            match remove_reminder_file(&path, &id) {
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
                            }
                        }
                        Job::AckReminder {
                            path,
                            id,
                            now_unix_ms,
                            local_day,
                        } => {
                            let res = ack_reminder_file(&path, &id, now_unix_ms, local_day);
                            match res {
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
                            }
                        }
                        Job::MarkReminderFired {
                            path,
                            id,
                            fired_ms,
                            fired_day,
                            now_unix_ms,
                        } => {
                            let res = mark_reminder_fired_file(
                                &path,
                                &id,
                                fired_ms,
                                fired_day,
                                now_unix_ms,
                            );
                            match res {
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
                            }
                        }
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
                    };
                    if worker_done_tx.send(done).is_err() {
                        break;
                    }
                }
            })
            .map_err(|e| io::Error::other(format!("起后台线程失败：{e}")))?;
        Ok(Worker {
            tx: Some(tx),
            done_tx,
            rx,
            handle: Some(handle),
        })
    }

    fn send(&self, job: Job) -> bool {
        self.tx.as_ref().is_some_and(|tx| tx.send(job).is_ok())
    }

    /// 交一件加提醒的活。线程没了就交不进去，返回 false，调用方据此报“没写”。
    pub(super) fn add_reminder(&self, path: PathBuf, draft: ReminderDraft) -> bool {
        self.send(Job::AddReminder { path, draft })
    }

    /// 交一件按编号删除提醒的活。线程没了返回 false。
    pub(super) fn remove_reminder(&self, path: PathBuf, id: String) -> bool {
        self.send(Job::RemoveReminder { path, id })
    }

    /// 交一件确认提醒（含单次定点标为 `once:done` 与 7 天清理）的活。
    pub(super) fn ack_reminder(
        &self,
        path: PathBuf,
        id: String,
        now_unix_ms: u64,
        local_day: LocalDay,
    ) -> bool {
        self.send(Job::AckReminder {
            path,
            id,
            now_unix_ms,
            local_day,
        })
    }

    /// 交一件记录提醒已触发基线（含 7 天清理）的活。
    pub(super) fn mark_reminder_fired(
        &self,
        path: PathBuf,
        id: String,
        fired_ms: u64,
        fired_day: LocalDay,
        now_unix_ms: u64,
    ) -> bool {
        self.send(Job::MarkReminderFired {
            path,
            id,
            fired_ms,
            fired_day,
            now_unix_ms,
        })
    }

    /// 交一件写入稍后提醒截止时刻的活。线程没了返回 false。
    pub(super) fn snooze_reminder(&self, path: PathBuf, id: String, snooze_until_ms: u64) -> bool {
        self.send(Job::SnoozeReminder {
            path,
            id,
            snooze_until_ms,
        })
    }

    /// 交一件开箱第四幕探活的活（走独立分离线程，不阻塞本地提醒队列与停机）。
    pub(super) fn ping_llm(&self, req_id: u64, provider: whisker_llm::Provider) -> bool {
        self.tx.is_some() && probe::spawn_ping_llm(self.done_tx.clone(), req_id, provider)
    }

    /// 交一件开箱第四幕拉取模型列表的活（走独立分离线程，不阻塞本地提醒队列与停机）。
    pub(super) fn list_models(&self, req_id: u64, provider: whisker_llm::Provider) -> bool {
        self.tx.is_some() && probe::spawn_list_models(self.done_tx.clone(), req_id, provider)
    }

    /// 取回已经做完的。主循环每拍调一次。
    pub(super) fn poll(&mut self) -> Vec<SideDone> {
        self.rx.try_iter().collect()
    }

    /// 退出前优雅停机：关闭本地写盘队列并有限时等待 `voocat-worker` 收尾（不等待已拆离的慢网探测线程）。
    /// 返回 `true` 表示线程已干净退出，`false` 表示超时放弃等待。
    pub(super) fn shutdown(&mut self, timeout: Duration) -> bool {
        drop(self.tx.take());
        let Some(handle) = self.handle.take() else {
            return true;
        };
        let deadline = Instant::now() + timeout;
        while !handle.is_finished() {
            if Instant::now() >= deadline {
                return false;
            }
            thread::sleep(Duration::from_millis(10));
        }
        let _ = handle.join();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reminder_is_written_off_the_main_thread_and_reported_back() {
        let dir = std::env::temp_dir().join(format!("voocat-worker-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("reminders.json");
        let mut worker = Worker::spawn().unwrap();
        let drafts = [
            ReminderDraft {
                text: "看看远处".into(),
                schedule: ReminderDraftSchedule::Interval {
                    every_minutes: 45,
                    from: Some(9 * 3600),
                    to: Some(18 * 3600),
                },
            },
            ReminderDraft {
                text: "晨会".into(),
                schedule: ReminderDraftSchedule::Daily {
                    at_hhmm: "09:30".into(),
                    weekdays: Some(vec![1, 2, 3, 4, 5]),
                },
            },
            ReminderDraft {
                text: "拿外卖".into(),
                schedule: ReminderDraftSchedule::Once {
                    label: "12:05".into(),
                    at_unix_ms: 1_700_000_060_000,
                },
            },
        ];
        for draft in drafts {
            assert!(worker.add_reminder(path.clone(), draft));
        }
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        let mut ids = Vec::new();
        while ids.len() < 3 {
            for done in worker.poll() {
                let SideDone::ReminderAdded(Ok(id)) = done else {
                    panic!("该写成功");
                };
                ids.push(id);
            }
            assert!(std::time::Instant::now() < deadline, "后台线程没回话");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let entries = crate::reminders::load(&path).unwrap();
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0].id, ids[0]);
        assert_eq!(entries[0].from.as_deref(), Some("09:00"));
        assert_eq!(entries[1].from.as_deref(), Some("daily:09:30"));
        assert_eq!(entries[1].weekdays.as_deref(), Some(&[1, 2, 3, 4, 5][..]));
        assert_eq!(entries[2].from.as_deref(), Some("once:12:05"));
        assert_eq!(entries[2].every_ms, 1_700_000_060_000);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn shutdown_waits_for_in_flight_ack_write() {
        let dir = std::env::temp_dir().join(format!("voocat-worker-flush-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("reminders.json");
        crate::reminders::update(&path, |entries| {
            entries.push(crate::reminders::ReminderEntry::new_once(
                "r1".into(),
                "关窗".into(),
                1_700_000_000_000,
                "20:00".into(),
                false,
            ));
            Ok(())
        })
        .unwrap();
        let mut worker = Worker::spawn().unwrap();
        assert!(worker.ack_reminder(
            path.clone(),
            "r1".into(),
            1_700_000_060_000,
            LocalDay(20261218)
        ));
        assert!(
            worker.shutdown(Duration::from_secs(2)),
            "shutdown 应等待写盘收尾"
        );
        let entries = crate::reminders::load(&path).unwrap();
        assert_eq!(entries[0].to.as_deref(), Some("once:done"));
        assert_eq!(entries[0].done_at_ms, Some(1_700_000_060_000));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn slow_probe_does_not_block_reminder_write_or_shutdown() {
        let dir = std::env::temp_dir().join(format!("voocat-worker-probe-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("reminders.json");
        let mut worker = Worker::spawn().unwrap();

        let (started_tx, started_rx) = mpsc::channel::<()>();
        let (release_tx, release_rx) = mpsc::channel::<()>();
        assert!(probe::spawn_probe_task(
            worker.done_tx.clone(),
            "voocat-probe-slow-test",
            move || {
                let _ = started_tx.send(());
                let _ = release_rx.recv();
                SideDone::ModelsListed {
                    req_id: 7,
                    result: Ok(vec!["demo".into()]),
                }
            },
        ));
        started_rx.recv_timeout(Duration::from_secs(2)).unwrap();

        // 慢网探测尚未返回时，提醒新增与稍后提醒写盘应立即可完成，且 shutdown(2s) 不超时。
        assert!(worker.add_reminder(
            path.clone(),
            ReminderDraft {
                text: "伸展".into(),
                schedule: ReminderDraftSchedule::Once {
                    label: "16:00".into(),
                    at_unix_ms: 1_700_000_000_000,
                },
            },
        ));
        let deadline = Instant::now() + Duration::from_secs(1);
        let mut added_id = None;
        while added_id.is_none() {
            for done in worker.poll() {
                if let SideDone::ReminderAdded(Ok(id)) = done {
                    added_id = Some(id);
                }
            }
            assert!(Instant::now() < deadline, "慢网探测不应阻塞提醒落盘");
            thread::sleep(Duration::from_millis(5));
        }
        let id = added_id.unwrap();
        assert!(worker.snooze_reminder(path.clone(), id.clone(), 1_700_000_600_000));
        let t0 = Instant::now();
        assert!(
            worker.shutdown(Duration::from_secs(2)),
            "慢网探测未返回时 shutdown(2s) 仍应快速成功"
        );
        assert!(
            t0.elapsed() < Duration::from_secs(1),
            "shutdown 不应被慢网探测拖慢"
        );
        let entries = crate::reminders::load(&path).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].id, id);
        assert_eq!(entries[0].snooze_until_ms, Some(1_700_000_600_000));

        drop(release_tx);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn add_reminder_at_prunes_expired_and_ack_clears_snooze() {
        let dir = std::env::temp_dir().join(format!("voocat-worker-prune-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("reminders.json");
        let now = 20 * 86_400_000u64;
        crate::reminders::update(&path, |entries| {
            let mut expired = crate::reminders::ReminderEntry::new_once(
                "r-old".into(),
                "旧单次".into(),
                1_000,
                "09:00".into(),
                true,
            );
            expired.done_at_ms = Some(now - crate::reminders::DONE_ONCE_RETENTION_MS);
            let done_recent = crate::reminders::ReminderEntry::new_once(
                "r-done".into(),
                "刚完成".into(),
                2_000,
                "10:00".into(),
                true,
            );
            let mut snoozed = crate::reminders::ReminderEntry::new_daily(
                "r-snooze".into(),
                "吃药".into(),
                "12:00".into(),
            );
            snoozed.snooze_until_ms = Some(now + 600_000);
            entries.extend([expired, done_recent, snoozed]);
            Ok(())
        })
        .unwrap();
        let added_id = add_reminder_at(
            &path,
            &ReminderDraft {
                text: "新提醒".into(),
                schedule: ReminderDraftSchedule::Daily {
                    at_hhmm: "18:00".into(),
                    weekdays: None,
                },
            },
            now,
        )
        .unwrap();
        let after_add = crate::reminders::load(&path).unwrap();
        assert!(
            !after_add.iter().any(|e| e.id == "r-old"),
            "超期条目应被清理"
        );
        assert!(after_add.iter().any(|e| e.id == added_id));

        assert!(!snooze_reminder_at(&path, "r-missing", now + 600_000).unwrap());
        assert!(!snooze_reminder_at(&path, "r-done", now + 600_000).unwrap());
        assert!(!snooze_reminder_at(&path, &added_id, 0).unwrap());
        assert!(snooze_reminder_at(&path, &added_id, now + 600_000).unwrap());
        assert!(!snooze_reminder_at(&path, &added_id, now + 600_000).unwrap());

        assert!(ack_reminder_file(&path, "r-snooze", now, LocalDay(20_261_218)).unwrap());
        let after_ack = crate::reminders::load(&path).unwrap();
        let item = after_ack.iter().find(|e| e.id == "r-snooze").unwrap();
        assert_eq!(item.snooze_until_ms, None);
        assert!(remove_reminder_file(&path, &added_id).unwrap());
        assert!(!remove_reminder_file(&path, &added_id).unwrap());
        assert!(
            !crate::reminders::load(&path)
                .unwrap()
                .iter()
                .any(|e| e.id == added_id)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
