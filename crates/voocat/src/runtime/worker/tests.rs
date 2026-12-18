//! 后台工作线程队列、慢网探活隔离与提醒落盘清理的单元测试。

use super::reminders::{
    ack_reminder_file, add_reminder_at, remove_reminder_file,
    snooze_reminder_file as snooze_reminder_at,
};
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
