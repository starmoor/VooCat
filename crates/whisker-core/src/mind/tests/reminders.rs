//! 心思的手动与日程提醒单元测试：时间窗、饥饿、时钟回拨、存档与动作标签往返。
//! 子模块导航：每天/单次/星期过滤与稍后提醒单测 `modes`，单次提醒陈年补弹宽限单测 `grace`。

use super::*;

mod grace;
mod modes;

#[test]
fn manual_reminder_respects_window_and_interval() {
    let mut mind = settled();
    mind.set_reminders(vec![Reminder::with_schedule(
        "r1".into(),
        "看看远处".into(),
        ReminderSchedule::Interval {
            every_ms: 3_600_000,
            from_secs: 9 * 3600,
            to_secs: 18 * 3600,
        },
    )]);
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
    let reminder = |id: &str| {
        Reminder::with_schedule(
            id.into(),
            "看看远处".into(),
            ReminderSchedule::Interval {
                every_ms: 3_600_000,
                from_secs: 0,
                to_secs: 0,
            },
        )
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
