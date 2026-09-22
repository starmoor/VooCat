//! 后台线程：会等锁的小事放到这里做，主循环不等。结果经 channel 回主循环，由它决定怎么收尾。
//! 现在只有加提醒一件：提醒表的跨进程锁最多等 3 秒，等在主循环上猫会僵住，
//! 低级键鼠钩子的回调也跑在那个线程上，停顿超过系统的超时钩子会被悄悄摘掉。

use std::{
    io,
    path::PathBuf,
    sync::mpsc::{self, Receiver, Sender},
    thread,
};

/// 一条还没落盘的提醒。字段已经在主循环上验过。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ReminderDraft {
    pub text: String,
    pub every_minutes: u64,
    /// 自零点起的秒数，要么都有要么都没有。
    pub from: Option<u32>,
    pub to: Option<u32>,
}

#[derive(Debug, Clone)]
pub(super) enum SideDone {
    /// 后台加提醒的结果，成功时带回新编号。
    ReminderAdded(Result<String, String>),
}

struct Job {
    path: PathBuf,
    draft: ReminderDraft,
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
                    let result = add_reminder(&job);
                    if done_tx.send(SideDone::ReminderAdded(result)).is_err() {
                        break;
                    }
                }
            })
            .map_err(|e| io::Error::other(format!("起后台线程失败：{e}")))?;
        Ok(Worker { tx, rx })
    }

    /// 交一件活。线程没了就交不进去，返回 false，调用方据此报“没写”。
    pub(super) fn add_reminder(&self, path: PathBuf, draft: ReminderDraft) -> bool {
        self.tx.send(Job { path, draft }).is_ok()
    }

    /// 取回已经做完的。主循环每拍调一次。
    pub(super) fn poll(&mut self) -> Vec<SideDone> {
        self.rx.try_iter().collect()
    }
}

/// 读、改、写都在锁里，与命令行 `reminder add` 排队。编号由 `fresh_id` 在锁里看着盘上的表来定。
fn add_reminder(job: &Job) -> Result<String, String> {
    let path = job.path.clone();
    crate::reminders::update(&path, |entries| {
        let id = crate::reminders::fresh_id(entries);
        entries.push(crate::reminders::ReminderEntry {
            id: id.clone(),
            text: job.draft.text.clone(),
            every_ms: job.draft.every_minutes * 60_000,
            from: job.draft.from.map(crate::reminders::format_clock),
            to: job.draft.to.map(crate::reminders::format_clock),
        });
        Ok::<_, io::Error>(id)
    })
    .map_err(|e| e.to_string())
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
        assert!(worker.add_reminder(
            path.clone(),
            ReminderDraft {
                text: "看看远处".into(),
                every_minutes: 45,
                from: Some(9 * 3600),
                to: Some(18 * 3600),
            },
        ));
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        let done = loop {
            if let Some(done) = worker.poll().first().cloned() {
                break done;
            }
            assert!(std::time::Instant::now() < deadline, "后台线程没回话");
            std::thread::sleep(std::time::Duration::from_millis(5));
        };
        // 结果要能比较，这里只看是不是成功并带了编号。
        let SideDone::ReminderAdded(Ok(id)) = done else {
            panic!("该写成功");
        };
        let entries = crate::reminders::load(&path).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].id, id);
        assert_eq!(entries[0].from.as_deref(), Some("09:00"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
