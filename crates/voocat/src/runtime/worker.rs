//! 后台线程：会等锁的小事与网络探活放到这里做，主循环不等。结果经 channel 回主循环，由它决定怎么收尾。
//! 提醒表的跨进程锁最多等 3 秒，开箱第四幕的探活可能等网络十来秒；等在主循环上猫会僵住，
//! 低级键鼠钩子的回调也跑在那个线程上，停顿超过系统的超时钩子会被悄悄摘掉。
//! 子模块导航：提醒落盘辅助 `reminders`。

use std::{
    io,
    path::PathBuf,
    sync::mpsc::{self, Receiver, Sender},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use whisker_core::time::LocalDay;

mod reminders;
#[cfg(test)]
use reminders::add_reminder_at;
use reminders::{ack_reminder_file, add_reminder, mark_reminder_fired_file, remove_reminder_file};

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
    PingLlm {
        req_id: u64,
        provider: whisker_llm::Provider,
    },
    ListModels {
        req_id: u64,
        provider: whisker_llm::Provider,
    },
}

pub(super) struct Worker {
    tx: Option<Sender<Job>>,
    rx: Receiver<SideDone>,
    handle: Option<JoinHandle<()>>,
}

impl Worker {
    pub(super) fn spawn() -> io::Result<Worker> {
        let (tx, jobs) = mpsc::channel::<Job>();
        let (done_tx, rx) = mpsc::channel::<SideDone>();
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
                        Job::PingLlm { req_id, provider } => SideDone::LlmPinged {
                            req_id,
                            result: ping_llm(&provider),
                        },
                        Job::ListModels { req_id, provider } => SideDone::ModelsListed {
                            req_id,
                            result: crate::llm_config::fetch_models(&provider),
                        },
                    };
                    if done_tx.send(done).is_err() {
                        break;
                    }
                }
            })
            .map_err(|e| io::Error::other(format!("起后台线程失败：{e}")))?;
        Ok(Worker {
            tx: Some(tx),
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

    /// 交一件开箱第四幕探活的活，不在主循环里等网络。
    pub(super) fn ping_llm(&self, req_id: u64, provider: whisker_llm::Provider) -> bool {
        self.send(Job::PingLlm { req_id, provider })
    }

    /// 交一件开箱第四幕拉取模型列表的活，不在主循环里等网络。
    pub(super) fn list_models(&self, req_id: u64, provider: whisker_llm::Provider) -> bool {
        self.send(Job::ListModels { req_id, provider })
    }

    /// 取回已经做完的。主循环每拍调一次。
    pub(super) fn poll(&mut self) -> Vec<SideDone> {
        self.rx.try_iter().collect()
    }

    /// 退出前优雅停机：关闭任务通道并有限时等待后台线程把在途写盘收尾。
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

fn ping_llm(provider: &whisker_llm::Provider) -> Result<(), whisker_llm::client::LlmError> {
    let client = whisker_llm::Client::new(Duration::from_secs(15))?;
    client.ping(provider)?;
    Ok(())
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
            let mut snoozed = crate::reminders::ReminderEntry::new_daily(
                "r-snooze".into(),
                "吃药".into(),
                "12:00".into(),
            );
            snoozed.snooze_until_ms = Some(now + 600_000);
            entries.extend([expired, snoozed]);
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
