//! 单次提醒陈年补弹宽限上限（ADR-013）与边界回归单元测试。

use super::*;
use crate::mind::reminder::ONCE_CATCHUP_GRACE_MS;

const BASE_MS: u64 = 1_700_000_000_000;

fn once(id: &str, text: &str, at_unix_ms: u64) -> Reminder {
    Reminder::with_schedule(
        id.into(),
        text.into(),
        ReminderSchedule::Once {
            at_unix_ms,
            done: false,
        },
    )
}

fn check_at(mind: &mut Mind, now_ms: u64) -> Option<Say> {
    let c = ctx(now_ms, 14 * 3600, Presence::Active);
    mind.morning_done = Some(c.day);
    mind.water_mark = Some(c.now);
    mind.observe(&c, &[])
}

#[test]
fn once_reminder_fires_at_exact_catchup_grace_boundary() {
    let mut mind = settled();
    mind.set_reminders(vec![once("o1", "刚好七天", BASE_MS)]);
    let say = check_at(&mut mind, BASE_MS + ONCE_CATCHUP_GRACE_MS).expect("恰好 7 天应正常补弹");
    assert_eq!(say.text, "刚好七天");
    assert_eq!(say.reason, Reason::Reminder { id: "o1".into() });
}

#[test]
fn once_reminder_past_catchup_grace_is_suppressed_without_mutating_record() {
    let mut mind = settled();
    mind.set_reminders(vec![
        once("stale", "陈年旧账", BASE_MS),
        once("fresh", "近期提醒", BASE_MS + 10_000),
    ]);
    let overdue = BASE_MS + ONCE_CATCHUP_GRACE_MS + 1;
    // stale 超期 1 毫秒被抑制且不阻断同拍后续仍处宽限内的提醒。
    let say = check_at(&mut mind, overdue).expect("近期提醒应继续正常补弹");
    assert_eq!(say.text, "近期提醒");
    assert!(mind.once_done.iter().any(|id| id == "stale"));
    assert_eq!(
        mind.reminders[0].schedule(),
        ReminderSchedule::Once {
            at_unix_ms: BASE_MS,
            done: false,
        },
        "抑制不得改写提醒完成态"
    );
    assert_eq!(mind.reminders.len(), 2, "抑制不得删除提醒条目");

    // 后续再次调用仍不补弹（包括跳过冷却直接调用 check_reminders）。
    let later = ctx(overdue + MIN_GAP_MS + 1_000, 14 * 3600, Presence::Active);
    assert!(mind.check_reminders(&later).is_none());
    assert!(check_at(&mut mind, overdue + MIN_GAP_MS + 2_000).is_none());
}

#[test]
fn once_reminder_past_grace_still_fires_once_when_snooze_is_due() {
    let mut mind = settled();
    let snooze_at = BASE_MS + ONCE_CATCHUP_GRACE_MS + 600_000;
    mind.set_reminders(vec![
        once("o1", "稍后再看", BASE_MS).with_snooze_until(Some(snooze_at)),
    ]);

    // 稍后时刻未到：既不触发也不提前加入 once_done。
    assert!(check_at(&mut mind, snooze_at - 1_000).is_none());
    assert!(!mind.once_done.iter().any(|id| id == "o1"));

    // 稍后到点：即使 at_unix_ms 已超 7 天仍正常补弹一次。
    let say = check_at(&mut mind, snooze_at).expect("有效稍后到期应正常补弹");
    assert_eq!(say.text, "稍后再看");

    // 同会话未确认前不再重复补弹。
    assert!(check_at(&mut mind, snooze_at + MIN_GAP_MS + 1_000).is_none());
}

#[test]
fn once_reminder_before_due_is_not_marked_done_and_fires_later() {
    let mut mind = settled();
    mind.set_reminders(vec![once("o1", "准点出发", BASE_MS)]);
    assert!(check_at(&mut mind, BASE_MS - 60_000).is_none());
    assert!(!mind.once_done.iter().any(|id| id == "o1"));

    let say = check_at(&mut mind, BASE_MS).expect("时钟推进到点后应正常触发");
    assert_eq!(say.text, "准点出发");
}

#[test]
fn suppressed_once_reminder_resumes_after_snooze_or_reschedule() {
    let overdue = BASE_MS + ONCE_CATCHUP_GRACE_MS + 1;

    // 1. 过期抑制后重读同时间快照保持抑制；显式 snooze_reminder 后到达新时刻可正常触发。
    let mut mind = settled();
    mind.set_reminders(vec![once("o1", "可延后", BASE_MS)]);
    assert!(check_at(&mut mind, overdue).is_none());
    mind.set_reminders(vec![once("o1", "可延后", BASE_MS)]);
    assert!(check_at(&mut mind, overdue + 1_000).is_none());
    let snooze_at = overdue + 600_000;
    mind.snooze_reminder("o1", snooze_at);
    assert!(check_at(&mut mind, snooze_at - 1_000).is_none());
    assert_eq!(
        check_at(&mut mind, snooze_at).expect("延后到点应触发").text,
        "可延后"
    );

    // 2. 过期抑制后经 set_reminders 替换为新时间可恢复触发。
    let mut rescheduled = settled();
    rescheduled.set_reminders(vec![once("o2", "可改期", BASE_MS)]);
    assert!(check_at(&mut rescheduled, overdue).is_none());
    let new_at = overdue + 300_000;
    rescheduled.set_reminders(vec![once("o2", "可改期", new_at)]);
    assert!(check_at(&mut rescheduled, new_at - 1_000).is_none());
    assert_eq!(
        check_at(&mut rescheduled, new_at)
            .expect("改期后到点应触发")
            .text,
        "可改期"
    );

    // 3. 已确认单次提醒遭遇同时间旧快照重载仍保持抑制，且不能被 snooze 复活。
    let mut acked = settled();
    acked.set_reminders(vec![once("o3", "已确认", BASE_MS)]);
    assert_eq!(check_at(&mut acked, BASE_MS).unwrap().text, "已确认");
    acked.ack_reminder("o3", UnixMs(BASE_MS), LocalDay(20_261_215));
    acked.snooze_reminder("o3", BASE_MS + 600_000);
    assert!(check_at(&mut acked, BASE_MS + 600_000).is_none());
    acked.set_reminders(vec![once("o3", "已确认", BASE_MS)]);
    assert!(check_at(&mut acked, BASE_MS + 600_000 + MIN_GAP_MS).is_none());
}
