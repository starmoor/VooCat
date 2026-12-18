//! 后台线程：本地提醒表等锁写盘留在专用 `voocat-worker` 队列，耗时的开箱网络探活拆离到独立分离线程。
//! 提醒表的跨进程锁最多等 3 秒，开箱第四幕的探活可能等网络十来秒；拆离后主循环不僵住，退出收尾 `shutdown(2s)` 也不会被慢网探测队头阻塞。
//! 子模块导航：任务分发 `jobs`，开箱网络探测分离通道 `probe`，提醒落盘辅助 `reminders`。

use std::{
    io,
    path::PathBuf,
    sync::mpsc::{self, Receiver, Sender},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use whisker_core::time::LocalDay;

mod jobs;
mod probe;
mod reminders;
#[cfg(test)]
mod tests;

use jobs::Job;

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
                    if worker_done_tx.send(jobs::run(job)).is_err() {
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
