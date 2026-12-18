//! 心思的每天/单次/星期过滤与稍后提醒（snooze）调度模式单元测试。

use super::*;

#[test]
fn daily_reminder_fires_once_per_day_and_skips_if_already_passed() {
    let mut mind = settled();
    mind.morning_done = Some(LocalDay(20_261_215));
    mind.set_reminders(vec![Reminder::with_schedule(
        "d1".into(),
        "晨会".into(),
        ReminderSchedule::Daily {
            at_secs: 9 * 3600 + 30 * 60,
        },
    )]);
    let before = ctx(
        9 * 3_600_000 + 29 * 60_000,
        9 * 3600 + 29 * 60,
        Presence::Active,
    );
    mind.water_mark = Some(before.now);
    assert!(mind.observe(&before, &[]).is_none());
    let at = ctx(
        9 * 3_600_000 + 30 * 60_000,
        9 * 3600 + 30 * 60,
        Presence::Active,
    );
    mind.water_mark = Some(at.now);
    let say = mind.observe(&at, &[]).unwrap();
    assert_eq!(say.text, "晨会");
    assert_eq!(say.reason, Reason::Reminder { id: "d1".into() });
    let later = ctx(10 * 3_600_000, 10 * 3600, Presence::Active);
    mind.water_mark = Some(later.now);
    assert!(mind.observe(&later, &[]).is_none());
    let mut next_day = ctx(
        33 * 3_600_000 + 30 * 60_000,
        9 * 3600 + 30 * 60,
        Presence::Active,
    );
    next_day.day = LocalDay(20_261_216);
    mind.morning_done = Some(next_day.day);
    mind.water_mark = Some(next_day.now);
    assert_eq!(mind.observe(&next_day, &[]).unwrap().text, "晨会");

    let mut mind2 = settled();
    mind2.morning_done = Some(LocalDay(20_261_215));
    mind2.set_reminders(vec![Reminder::with_schedule(
        "d2".into(),
        "喝茶".into(),
        ReminderSchedule::Daily {
            at_secs: 9 * 3600 + 30 * 60,
        },
    )]);
    let afternoon = ctx(15 * 3_600_000, 15 * 3600, Presence::Active);
    mind2.water_mark = Some(afternoon.now);
    assert!(mind2.observe(&afternoon, &[]).is_none());
    let mut tomorrow = ctx(39 * 3_600_000, 9 * 3600 + 30 * 60, Presence::Active);
    tomorrow.day = LocalDay(20_261_216);
    mind2.morning_done = Some(tomorrow.day);
    mind2.water_mark = Some(tomorrow.now);
    assert_eq!(mind2.observe(&tomorrow, &[]).unwrap().text, "喝茶");
}

#[test]
fn once_reminder_fires_once_per_session_and_requires_ack_to_finish() {
    let mut mind = settled();
    mind.morning_done = Some(LocalDay(20_261_215));
    let target = 14 * 3_600_000 + 10 * 60_000;
    mind.set_reminders(vec![Reminder::with_schedule(
        "o1".into(),
        "拿快递".into(),
        ReminderSchedule::Once {
            at_unix_ms: target,
            done: false,
        },
    )]);
    let early = ctx(target - 1_000, 14 * 3600 + 9 * 60, Presence::Active);
    mind.water_mark = Some(early.now);
    assert!(mind.observe(&early, &[]).is_none());
    let due = ctx(target, 14 * 3600 + 10 * 60, Presence::Active);
    mind.water_mark = Some(due.now);
    assert_eq!(mind.observe(&due, &[]).unwrap().text, "拿快递");
    let after = ctx(target + 3_600_000, 15 * 3600 + 10 * 60, Presence::Active);
    mind.water_mark = Some(after.now);
    assert!(mind.observe(&after, &[]).is_none(), "同会话去重不重复响");

    // 模拟未点确认就重启：持久化仍是 done=false，重启后应再响一次。
    let mut restarted = settled();
    restarted.morning_done = Some(LocalDay(20_261_215));
    restarted.set_reminders(vec![Reminder::with_schedule(
        "o1".into(),
        "拿快递".into(),
        ReminderSchedule::Once {
            at_unix_ms: target,
            done: false,
        },
    )]);
    restarted.water_mark = Some(after.now);
    assert_eq!(restarted.observe(&after, &[]).unwrap().text, "拿快递");
    restarted.ack_reminder("o1", after.now, after.day);
    let much_later = ctx(target + 7_200_000, 16 * 3600 + 10 * 60, Presence::Active);
    restarted.water_mark = Some(much_later.now);
    assert!(
        restarted.observe(&much_later, &[]).is_none(),
        "确认后不再响"
    );
}

#[test]
fn daily_reminder_persisted_last_fired_day_skips_same_day_restart() {
    let mut mind = settled();
    mind.morning_done = Some(LocalDay(20_261_215));
    mind.set_reminders(vec![
        Reminder::with_schedule(
            "d1".into(),
            "吃维D".into(),
            ReminderSchedule::Daily { at_secs: 9 * 3600 },
        )
        .with_state(Some(9 * 3_600_000), Some(LocalDay(20_261_215))),
    ]);
    let same_day = ctx(10 * 3_600_000, 10 * 3600, Presence::Active);
    mind.water_mark = Some(same_day.now);
    assert!(mind.observe(&same_day, &[]).is_none(), "当日已触发不再响");

    let mut next_day = ctx(33 * 3_600_000, 9 * 3600, Presence::Active);
    next_day.day = LocalDay(20_261_216);
    mind.morning_done = Some(next_day.day);
    mind.water_mark = Some(next_day.now);
    assert_eq!(mind.observe(&next_day, &[]).unwrap().text, "吃维D");
}

#[test]
fn reminders_disabled_skips_manual_reminders() {
    let mut mind = settled();
    mind.morning_done = Some(LocalDay(20_261_215));
    mind.set_reminders_enabled(false);
    mind.set_reminders(vec![Reminder::with_schedule(
        "o1".into(),
        "站起来".into(),
        ReminderSchedule::Once {
            at_unix_ms: 1000,
            done: false,
        },
    )]);
    let c = ctx(10 * 3_600_000, 10 * 3600, Presence::Active);
    mind.water_mark = Some(c.now);
    assert!(mind.observe(&c, &[]).is_none(), "非主控实例不触发手动提醒");
    mind.set_reminders_enabled(true);
    assert_eq!(mind.observe(&c, &[]).unwrap().text, "站起来");
}

#[test]
fn disabled_and_weekdays_filter_reminders() {
    let mut mind = settled();
    mind.set_reminders(vec![
        Reminder::with_schedule(
            "off".into(),
            "已停用".into(),
            ReminderSchedule::Once {
                at_unix_ms: 1_000,
                done: false,
            },
        )
        .with_enabled(false),
        Reminder::with_schedule(
            "wd".into(),
            "工作日站会".into(),
            ReminderSchedule::Daily { at_secs: 9 * 3600 },
        )
        .with_weekdays(Some(&[1, 2, 3, 4, 5])),
        Reminder::with_schedule(
            "once-sat".into(),
            "单次忽略星期".into(),
            ReminderSchedule::Once {
                at_unix_ms: 50 * 3_600_000,
                done: false,
            },
        )
        .with_weekdays(Some(&[1])),
    ]);
    // 2026-12-18 为周五（5），2026-12-19 为周六（6），2026-12-20 为周日（7），2026-12-21 为周一（1）。
    for (ymd, hour_base, expect) in [
        (20_261_218, 10u64, Some("工作日站会")),
        (20_261_219, 34, None),
        (20_261_220, 58, Some("单次忽略星期")),
        (20_261_221, 82, Some("工作日站会")),
    ] {
        let mut c = ctx(hour_base * 3_600_000, 9 * 3600, Presence::Active);
        c.day = LocalDay(ymd);
        mind.morning_done = Some(c.day);
        mind.water_mark = Some(c.now);
        let got = mind.observe(&c, &[]).map(|s| s.text);
        assert_eq!(got.as_deref(), expect, "ymd={ymd}");
    }
}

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
