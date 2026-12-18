//! 心思的手动与日程提醒单元测试：时间窗、饥饿、时钟回拨、存档与动作标签往返。

use super::*;

#[test]
fn manual_reminder_respects_window_and_interval() {
    let mut mind = settled();
    mind.set_reminders(vec![Reminder {
        id: "r1".into(),
        text: "看看远处".into(),
        every_ms: 3_600_000,
        from_secs: 9 * 3600,
        to_secs: 18 * 3600,
        last_fired_ms: None,
        last_fired_day: None,
    }]);
    let evening = ctx(20 * 3_600_000, 20 * 3600, Presence::Active);
    mind.water_mark = Some(evening.now);
    assert!(mind.observe(&evening, &[]).is_none(), "窗外不提醒");
    // 这个测试只看手动提醒，先把早上好记成说过了。
    mind.morning_done = Some(evening.day);
    let morning = ctx(10 * 3_600_000, 10 * 3600, Presence::Active);
    mind.water_mark = Some(morning.now);
    assert!(
        mind.observe(&morning, &[]).is_none(),
        "无基线间隔提醒首次只建立基线不立即响"
    );
    let soon = ctx(morning.now.0 + MIN_GAP_MS + 1, 10 * 3600, Presence::Active);
    assert!(mind.observe(&soon, &[]).is_none(), "间隔没到不重复");
    let later = ctx(morning.now.0 + 3_600_000, 11 * 3600, Presence::Active);
    let say = mind.observe(&later, &[]).unwrap();
    assert_eq!(say.text, "看看远处");
    // 时钟回拨导致上次触发时刻在“未来”，应重新以当前时刻起算而不是立即响或永久卡死。
    mind.mark("r1", UnixMs(later.now.0 + 10_000_000));
    let rollback = ctx(later.now.0 + MIN_GAP_MS + 1, 11 * 3600, Presence::Active);
    mind.water_mark = Some(rollback.now);
    assert!(mind.observe(&rollback, &[]).is_none(), "回拨后重新起算");
    let after_rollback = ctx(rollback.now.0 + 3_600_000, 12 * 3600, Presence::Active);
    assert_eq!(mind.observe(&after_rollback, &[]).unwrap().text, "看看远处");
}

#[test]
fn hungry_cat_begs_but_not_too_often() {
    let mut mind = settled();
    let mut c = ctx(60_000, 14 * 3600, Presence::Active);
    c.needs.hunger = 80.0;
    let say = mind.observe(&c, &[]).unwrap();
    assert_eq!(say.reason, Reason::Hungry);
    c.now = UnixMs(60_000 + 1000);
    assert!(mind.observe(&c, &[]).is_none());
    c.now = UnixMs(60_000 + BEG_EVERY_MS + 1);
    assert!(mind.observe(&c, &[]).is_some());
}

#[test]
fn a_water_mark_in_the_future_starts_over() {
    let mut mind = settled();
    // 存档里的喝水时刻在“未来”：两次启动之间系统时间被回拨过，那一刻不会再到了。
    mind.water_mark = Some(UnixMs(3_600_000 + 3_600_000));
    let c = ctx(3_600_000, 14 * 3600, Presence::Active);
    assert!(mind.observe(&c, &[]).is_none());
    assert_eq!(
        mind.water_mark,
        Some(c.now),
        "从现在重新起算，不等墙钟走回那个时刻"
    );
    let due = ctx(c.now.0 + WATER_EVERY_MS, 15 * 3600, Presence::Active);
    assert!(mind.observe(&due, &[]).is_some(), "一个间隔之后照常提醒");
}

#[test]
fn marks_survive_save_and_restore() {
    let mut mind = settled();
    let c = ctx(9 * 3_600_000, 9 * 3600, Presence::Active);
    let _ = mind.observe(&c, &[]);
    let marks = mind.marks();
    let mut fresh = Mind::new();
    fresh.restore(marks.0, marks.1);
    assert_eq!(fresh.marks(), marks);
}

#[test]
fn removed_reminders_lose_their_fired_mark() {
    let mut mind = Mind::new();
    let reminder = |id: &str| Reminder {
        id: id.into(),
        text: "看看远处".into(),
        every_ms: 3_600_000,
        from_secs: 0,
        to_secs: 0,
        last_fired_ms: None,
        last_fired_day: None,
    };
    mind.set_reminders(vec![reminder("r1"), reminder("r2")]);
    mind.mark("r1", UnixMs(1_000));
    mind.mark("r2", UnixMs(2_000));
    // 重读同一张表，在册的时刻要留着，不然每重读一次间隔就清零。
    mind.set_reminders(vec![reminder("r1"), reminder("r2")]);
    assert_eq!(
        mind.last_fired,
        [
            ("r1".to_string(), UnixMs(1_000)),
            ("r2".to_string(), UnixMs(2_000))
        ]
    );
    // 删掉的提醒不再占着这张表。
    mind.set_reminders(vec![reminder("r2")]);
    assert_eq!(mind.last_fired, [("r2".to_string(), UnixMs(2_000))]);
}

#[test]
fn window_helpers() {
    assert!(in_window(3600, (3600, 7200)));
    assert!(!in_window(7200, (3600, 7200)));
    assert!(in_window(3600, (22 * 3600, 6 * 3600)));
    assert!(in_window(3, (0, 0)));
}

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
fn action_labels_round_trip() {
    for a in [
        Action::Eat,
        Action::Drink,
        Action::Play,
        Action::Snack,
        Action::Pet,
    ] {
        assert_eq!(Action::from_label(a.label()), Some(a));
    }
    assert_eq!(
        Action::from_label("伸懒腰"),
        None,
        "猫自己的动作不出现在菜单里"
    );
}
