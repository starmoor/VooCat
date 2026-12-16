//! 后台线程：会等锁的小事与网络探活放到这里做，主循环不等。结果经 channel 回主循环，由它决定怎么收尾。
//! 提醒表的跨进程锁最多等 3 秒，开箱第四幕的探活可能等网络十来秒；等在主循环上猫会僵住，
//! 低级键鼠钩子的回调也跑在那个线程上，停顿超过系统的超时钩子会被悄悄摘掉。

use std::{
    io,
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, Sender},
    thread,
    time::Duration,
};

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
    tx: Sender<Job>,
    rx: Receiver<SideDone>,
}

impl Worker {
    pub(super) fn spawn() -> io::Result<Worker> {
        let (tx, jobs) = mpsc::channel::<Job>();
        let (done_tx, rx) = mpsc::channel::<SideDone>();
        thread::Builder::new()
            .name("voocat-worker".into())
            .spawn(move || {
                for job in jobs {
                    let done = match job {
                        Job::AddReminder { path, draft } => {
                            SideDone::ReminderAdded(add_reminder(&path, &draft))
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
        Ok(Worker { tx, rx })
    }

    /// 交一件加提醒的活。线程没了就交不进去，返回 false，调用方据此报“没写”。
    pub(super) fn add_reminder(&self, path: PathBuf, draft: ReminderDraft) -> bool {
        self.tx.send(Job::AddReminder { path, draft }).is_ok()
    }

    /// 交一件开箱第四幕探活的活，不在主循环里等网络。
    pub(super) fn ping_llm(&self, req_id: u64, provider: whisker_llm::Provider) -> bool {
        self.tx.send(Job::PingLlm { req_id, provider }).is_ok()
    }

    /// 交一件开箱第四幕拉取模型列表的活，不在主循环里等网络。
    pub(super) fn list_models(&self, req_id: u64, provider: whisker_llm::Provider) -> bool {
        self.tx.send(Job::ListModels { req_id, provider }).is_ok()
    }

    /// 取回已经做完的。主循环每拍调一次。
    pub(super) fn poll(&mut self) -> Vec<SideDone> {
        self.rx.try_iter().collect()
    }
}

/// 读、改、写都在锁里，与命令行 `reminder add` 排队。编号由 `fresh_id` 在锁里看着盘上的表来定。
fn add_reminder(path: &Path, draft: &ReminderDraft) -> Result<String, String> {
    crate::reminders::update(path, |entries| {
        let id = crate::reminders::fresh_id(entries);
        let entry = match &draft.schedule {
            ReminderDraftSchedule::Interval {
                every_minutes,
                from,
                to,
            } => crate::reminders::ReminderEntry {
                id: id.clone(),
                text: draft.text.clone(),
                every_ms: every_minutes.saturating_mul(60_000),
                from: from.map(crate::reminders::format_clock),
                to: to.map(crate::reminders::format_clock),
            },
            ReminderDraftSchedule::Daily { at_hhmm } => crate::reminders::ReminderEntry::new_daily(
                id.clone(),
                draft.text.clone(),
                at_hhmm.clone(),
            ),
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
        assert_eq!(entries[2].from.as_deref(), Some("once:12:05"));
        assert_eq!(entries[2].every_ms, 1_700_000_060_000);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
