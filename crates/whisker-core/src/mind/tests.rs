//! 心思的单元测试：每条规则什么时候想说话、说的是哪一类、什么时候不说。
//! 子模块导航：手动与日程提醒用例 `reminders`。
//! 话本身不在内核里，这里只看原因与顺手做的动作；每类原因的话由默认台词的内置 mod 给，在 voocat 那边测。

use super::*;

#[cfg(test)]
mod reminders;

fn ctx(now: u64, secs: u32, presence: Presence) -> MindContext {
    MindContext {
        now: UnixMs(now),
        day: LocalDay(20_261_215),
        local: LocalTime(secs),
        presence,
        needs: Needs {
            hunger: 30.0,
            thirst: 25.0,
            fatigue: 20.0,
            weight: 30.0,
            happiness: 70.0,
            ..Needs::default()
        },
    }
}

fn away(left_min: u64, back_min: u64) -> Signal {
    Signal::Returned(Box::new(crate::perceive::Away {
        left: UnixMs(left_min * 60_000),
        back: UnixMs(back_min * 60_000),
    }))
}

/// 下午两点十分，已经起过算，之后只看被测的那条规则。
fn settled() -> Mind {
    let mut mind = Mind::new();
    let c = ctx(3_600_000, 14 * 3600 + 600, Presence::Active);
    assert!(mind.observe(&c, &[]).is_none(), "起算那一拍不说话");
    mind
}

#[cfg(test)]
mod cases {
    use super::*;

    #[test]
    fn lunch_return_asks_about_the_meal() {
        let mut mind = settled();
        let c = ctx(720 * 60_000, 12 * 3600, Presence::Active);
        mind.water_mark = Some(c.now);
        let say = mind.observe(&c, &[away(660, 720)]).unwrap();
        assert_eq!(
            say.reason,
            Reason::Returned {
                minutes: 60,
                back: Back::Lunch
            }
        );
        // 话不在内核里：除了手动提醒，文字都是空的。
        assert!(say.text.is_empty(), "{}", say.text);
    }

    #[test]
    fn dinner_and_long_away_pick_other_lines() {
        let mut mind = settled();
        let c = ctx(19 * 3_600_000, 19 * 3600, Presence::Active);
        mind.water_mark = Some(c.now);
        let say = mind.observe(&c, &[away(18 * 60, 19 * 60)]).unwrap();
        assert_eq!(
            say.reason,
            Reason::Returned {
                minutes: 60,
                back: Back::Dinner
            }
        );
        let mut mind = settled();
        let c = ctx(16 * 3_600_000, 16 * 3600, Presence::Active);
        mind.water_mark = Some(c.now);
        let say = mind.observe(&c, &[away(8 * 60, 16 * 60)]).unwrap();
        assert_eq!(
            say.reason,
            Reason::Returned {
                minutes: 480,
                back: Back::Long
            }
        );
    }

    #[test]
    fn short_away_is_not_mentioned() {
        let mut mind = settled();
        let c = ctx(10 * 60_000, 14 * 3600, Presence::Active);
        // 离开 30 秒就回来，不值得打招呼。
        let brief = Signal::Returned(Box::new(crate::perceive::Away {
            left: UnixMs(570_000),
            back: UnixMs(600_000),
        }));
        let got = mind.observe(&c, &[brief]);
        assert!(got.is_none(), "离开半分钟不该打招呼，却说了 {got:?}");
        // 离开一分钟以上才打招呼。
        let got = mind.observe(&c, &[away(9, 10)]).unwrap();
        assert_eq!(
            got.reason,
            Reason::Returned {
                minutes: 1,
                back: Back::Short
            }
        );
    }

    #[test]
    fn water_reminder_comes_with_a_drink_and_then_waits() {
        let mut mind = settled();
        let start = 3_600_000u64;
        let due = ctx(start + WATER_EVERY_MS, 15 * 3600 - 60, Presence::Active);
        let say = mind.observe(&due, &[]).unwrap();
        assert_eq!(say.with, Some(Action::Drink));
        assert_eq!(say.reason, Reason::Water);
        // 冷却期内不唠叨。
        let c2 = ctx(due.now.0 + 10_000, 15 * 3600 - 60, Presence::Active);
        assert!(mind.observe(&c2, &[]).is_none());
        // 过了冷却期但没到喝水的间隔，也不说。
        let c3 = ctx(due.now.0 + MIN_GAP_MS + 1, 15 * 3600 - 60, Presence::Active);
        assert!(mind.observe(&c3, &[]).is_none());
        let c4 = ctx(due.now.0 + WATER_EVERY_MS + 1, 16 * 3600, Presence::Active);
        assert!(mind.observe(&c4, &[]).is_some());
    }

    #[test]
    fn no_reminders_while_away() {
        let mut mind = Mind::new();
        let c = ctx(3_600_000, 10 * 3600, Presence::Away);
        assert!(mind.observe(&c, &[]).is_none());
        // 人不在久了，回来那一刻才说。
        let back = ctx(4 * 3_600_000, 10 * 3600, Presence::Active);
        let say = mind
            .observe(
                &back,
                &[Signal::PresenceChanged {
                    from: Presence::Away,
                    to: Presence::Active,
                }],
            )
            .unwrap();
        assert_eq!(say.reason, Reason::Morning);
    }

    #[test]
    fn work_streak_nags_at_fifty_minutes() {
        let mut mind = settled();
        let c = ctx(60_000, 14 * 3600, Presence::Active);
        assert!(
            mind.observe(&c, &[Signal::WorkStreak(25)]).is_none(),
            "25 分钟还不提醒"
        );
        let c3 = ctx(60_000 + 50 * 60_000, 14 * 3600 + 50 * 60, Presence::Active);
        mind.water_mark = Some(c3.now);
        let say = mind.observe(&c3, &[Signal::WorkStreak(50)]).unwrap();
        assert_eq!(say.with, Some(Action::Stretch));
        assert_eq!(say.reason, Reason::WorkStreak { minutes: 50 });
        assert_eq!(say.with, Some(Action::Stretch));
    }

    #[test]
    fn morning_once_a_day_only_in_the_morning() {
        let mut mind = Mind::new();
        let c = ctx(2 * 3_600_000, 2 * 3600, Presence::Active);
        assert!(mind.observe(&c, &[]).is_none(), "凌晨不说话");
        assert_eq!(mind.morning_done, None);
        let c2 = ctx(8 * 3_600_000, 8 * 3600, Presence::Active);
        let say = mind.observe(&c2, &[]).unwrap();
        assert_eq!(say.reason, Reason::Morning);
        let c3 = ctx(9 * 3_600_000, 9 * 3600, Presence::Active);
        mind.water_mark = Some(c3.now);
        assert!(mind.observe(&c3, &[]).is_none(), "一天只说一次");
    }

    #[test]
    fn boot_in_the_morning_greets() {
        let mut mind = settled();
        let c = ctx(9 * 3_600_000, 9 * 3600 + 300, Presence::Active);
        mind.water_mark = Some(c.now);
        let say = mind.observe(&c, &[Signal::Booted]).unwrap();
        assert_eq!(say.reason, Reason::Morning);
        assert_eq!(mind.morning_done, Some(c.day));
    }

    #[test]
    fn boot_does_not_repeat_todays_greeting() {
        let mut mind = Mind::new();
        let c = ctx(8 * 3_600_000, 8 * 3600, Presence::Active);
        assert!(mind.observe(&c, &[]).is_some(), "开机后第一次照面说早上好");
        // 说完之后电脑重启，存档带着今天的记录回来，开机信号再来一次也不该重复。
        let reboot = ctx(8 * 3_600_000 + 600_000, 8 * 3600 + 600, Presence::Active);
        assert!(
            mind.observe(&reboot, &[Signal::Booted]).is_none(),
            "一天只说一次"
        );
    }

    #[test]
    fn boot_is_not_greeted_while_the_owner_is_away() {
        let mut mind = Mind::new();
        // 开机时主人不在。对着空房间说早上好会把今天这一次用掉，人回来反而听不到。
        let alone = ctx(9 * 3_600_000, 9 * 3600, Presence::Away);
        assert!(mind.observe(&alone, &[Signal::Booted]).is_none());
        assert_eq!(mind.morning_done, None);
        let back = ctx(10 * 3_600_000, 10 * 3600, Presence::Active);
        let say = mind.observe(&back, &[]).unwrap();
        assert_eq!(say.reason, Reason::Morning);
    }

    #[test]
    fn a_long_sleep_restarts_the_water_clock() {
        let mut mind = Mind::new();
        let stale = UnixMs(1_000_000);
        mind.restore(Some(stale), None);
        // 只离开一小会儿，比如换新版本重启：接着算，不重复催。
        mind.back_from_sleep(10 * 60_000);
        assert_eq!(mind.marks().0, Some(stale));
        // 睡够一个喝水间隔：旧账作废，从回来那一刻重新起算。
        mind.back_from_sleep(WATER_EVERY_MS);
        assert_eq!(mind.marks().0, None);
    }

    #[test]
    fn resume_after_a_long_sleep_is_mentioned_once() {
        let mut mind = settled();
        let c = ctx(9 * 3_600_000, 16 * 3600, Presence::Active);
        mind.water_mark = Some(c.now);
        assert!(
            mind.observe(&c, &[Signal::Resumed { slept_ms: 60_000 }])
                .is_none(),
            "打了个盹不算"
        );
        let say = mind
            .observe(
                &c,
                &[Signal::Resumed {
                    slept_ms: 2 * 3_600_000,
                }],
            )
            .unwrap();
        assert_eq!(say.reason, Reason::Resumed { minutes: 120 });
    }
}
