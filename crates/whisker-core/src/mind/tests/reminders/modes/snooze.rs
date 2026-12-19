//! 稍后提醒（snooze）延后触发、跨宽限补弹与确认清零单元测试。

use super::*;

#[test]
fn snooze_defers_fires_past_grace_and_clears_on_ack() {
    let mut mind = settled();
    let day = LocalDay(20_261_218);
    let snooze_at = 10 * 3_600_000;
    let daily = || {
        Reminder::with_schedule(
            "d1".into(),
            "晨会".into(),
            ReminderSchedule::Daily { at_secs: 9 * 3600 },
        )
        .with_snooze_until(Some(snooze_at))
    };
    mind.set_reminders(vec![daily()]);
    mind.morning_done = Some(day);

    // 原定 09:00 已被暂缓至 10:00，09:00 与 09:59 均不触发。
    for (ms, secs) in [
        (9 * 3_600_000, 9 * 3600),
        (snooze_at - 60_000, 9 * 3600 + 3540),
    ] {
        let mut c = ctx(ms, secs, Presence::Active);
        c.day = day;
        mind.water_mark = Some(c.now);
        assert!(mind.observe(&c, &[]).is_none());
    }

    // 10:00 已过 60s 宽限窗，仍应补弹这一次稍后提醒；同会话未确认前不重复触发。
    let mut due = ctx(snooze_at, 10 * 3600, Presence::Active);
    due.day = day;
    mind.water_mark = Some(due.now);
    assert_eq!(mind.observe(&due, &[]).unwrap().text, "晨会");
    // 重读相同 snooze_until_ms 保留会话去重，不重复响。
    mind.set_reminders(vec![daily()]);
    let mut again = ctx(
        snooze_at + MIN_GAP_MS + 1_000,
        10 * 3600 + 60,
        Presence::Active,
    );
    again.day = day;
    mind.water_mark = Some(again.now);
    assert!(mind.observe(&again, &[]).is_none());

    // ack 后清除 snooze_until_ms；即使盘上尚未落盘的旧快照重载也不会重弹，刷新为新稍后时间后会再次到点触发。
    mind.ack_reminder("d1", again.now, day);
    assert_eq!(mind.reminders[0].snooze_until_ms, None);
    mind.set_reminders(vec![daily()]);
    let mut stale = ctx(
        again.now.0 + MIN_GAP_MS + 1_000,
        10 * 3600 + 120,
        Presence::Active,
    );
    stale.day = day;
    mind.water_mark = Some(stale.now);
    assert!(mind.observe(&stale, &[]).is_none());
    let snooze_2 = snooze_at + 600_000;
    mind.set_reminders(vec![daily().with_snooze_until(Some(snooze_2))]);
    assert_eq!(mind.reminders[0].snooze_until_ms, Some(snooze_2));
    let mut due2 = ctx(snooze_2, 10 * 3600 + 600, Presence::Active);
    due2.day = day;
    mind.water_mark = Some(due2.now);
    assert_eq!(mind.observe(&due2, &[]).unwrap().text, "晨会");

    // Once 提醒在 snooze 期间暂缓，到点后仍受 pending_once 与 once_done 约束。
    let once_target = snooze_2 + 60_000;
    let once_snooze = once_target + 300_000;
    mind.set_reminders(vec![
        Reminder::with_schedule(
            "o1".into(),
            "回电话".into(),
            ReminderSchedule::Once {
                at_unix_ms: once_target,
                done: false,
            },
        )
        .with_snooze_until(Some(once_snooze)),
    ]);
    let mut mid = ctx(once_target + 60_000, 10 * 3600 + 720, Presence::Active);
    mid.day = day;
    mind.water_mark = Some(mid.now);
    assert!(mind.observe(&mid, &[]).is_none());
    let mut hit = ctx(once_snooze, 10 * 3600 + 960, Presence::Active);
    hit.day = day;
    mind.water_mark = Some(hit.now);
    assert_eq!(mind.observe(&hit, &[]).unwrap().text, "回电话");
    mind.ack_reminder("o1", hit.now, day);
    assert_eq!(mind.reminders[0].snooze_until_ms, None);
    let mut later = ctx(once_snooze + 600_000, 10 * 3600 + 1560, Presence::Active);
    later.day = day;
    mind.water_mark = Some(later.now);
    assert!(mind.observe(&later, &[]).is_none());
}
