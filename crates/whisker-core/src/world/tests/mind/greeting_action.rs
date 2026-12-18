//! 离开/回来/早安问候伴随短动作与抑制门控单元测试。

use super::*;
use crate::{
    apps::Category,
    behavior::MicroId,
    mind::{Back, Reason, Reminder, ReminderSchedule},
    perceive::WindowInfo,
};

/// 北京时间 08:00（落在早安问候时间窗 `05:00..11:00` 内）。
const MORNING_8AM: u64 = NOON - 4 * 3_600_000;

fn has_micro(w: &World, id: MicroId) -> bool {
    let (detail, expressive) = w.active_micro_ids();
    detail == Some(id) || expressive == Some(id)
}

fn has_flavor_speak(effects: &[Effect]) -> bool {
    effects.iter().any(|e| {
        matches!(
            e,
            Effect::Speak {
                reason: Reason::Flavor(_),
                ..
            }
        )
    })
}

#[test]
fn morning_greeting_triggers_yawn_without_leaking_flavor() {
    let mut w = world();
    let effects = observe(&mut w, MORNING_8AM, 100, 0);
    assert_eq!(speak_of(&effects), Some(&Reason::Morning));
    assert_eq!(w.behavior(), Behavior::Yawn);
    assert!(
        w.behavior.take_flavor_entry().is_none(),
        "Yawn 产生的风味台词提示应在当拍被消费清空"
    );
    let tick_fx = w.handle(Event::Tick { now: MonoMs(200) });
    assert!(
        !has_flavor_speak(&tick_fx),
        "下一拍 Tick 不得泄漏 Yawn 风味台词：{tick_fx:?}"
    );
}

#[test]
fn resumed_greeting_wakes_and_triggers_yawn() {
    let (mut w, start) = asleep();
    let suspend_at = NOON + start;
    let resume_at = suspend_at + 60 * 60_000;
    let _ = w.handle(Event::Lifecycle {
        what: Lifecycle::Suspend,
        now: UnixMs(suspend_at),
    });
    let _ = w.handle(Event::Lifecycle {
        what: Lifecycle::Resume,
        now: UnixMs(resume_at),
    });
    w.mind.restore(Some(UnixMs(resume_at)), None);
    let effects = observe(&mut w, resume_at, start + 100, 0);
    assert_eq!(speak_of(&effects), Some(&Reason::Resumed { minutes: 60 }));
    assert_eq!(w.behavior(), Behavior::Yawn);
    assert!(w.behavior.take_flavor_entry().is_none());
}

#[test]
fn returned_greeting_triggers_slow_blink_from_idle_and_sleep() {
    // 空闲态回来触发 SlowBlink，不打断主行为。
    let mut w = world();
    observe(&mut w, NOON - 3_600_000, 0, 0);
    assert_eq!(w.behavior(), Behavior::Idle);
    lock_and_unlock_at_lunch(&mut w);
    let effects = observe(&mut w, NOON + 5 * 60_000, 200, 0);
    assert_eq!(
        speak_of(&effects),
        Some(&Reason::Returned {
            minutes: 95,
            back: Back::Lunch,
        })
    );
    assert_eq!(w.behavior(), Behavior::Idle);
    assert!(has_micro(&w, MicroId::SlowBlink));

    // 睡眠态回来先由 wake_behavior 落到 Idle，再成功触发 SlowBlink。
    let (mut sleeping, start) = asleep();
    let lock_at = NOON + start;
    let unlock_at = lock_at + 10 * 60_000;
    let _ = sleeping.handle(Event::Lifecycle {
        what: Lifecycle::Lock,
        now: UnixMs(lock_at),
    });
    let _ = sleeping.handle(Event::Lifecycle {
        what: Lifecycle::Unlock,
        now: UnixMs(unlock_at),
    });
    sleeping.mind.restore(Some(UnixMs(unlock_at)), None);
    let wake_fx = observe(&mut sleeping, unlock_at, start + 100, 0);
    assert!(matches!(speak_of(&wake_fx), Some(Reason::Returned { .. })));
    assert_eq!(sleeping.behavior(), Behavior::Idle);
    assert!(has_micro(&sleeping, MicroId::SlowBlink));
}

#[test]
fn greeting_action_is_suppressed_by_fullscreen_held_and_support_lost() {
    // 全屏门控：Morning 不触发 Yawn，Returned 不触发 SlowBlink。
    let mut full = world();
    full.perception.windows.push(WindowInfo {
        id: 1,
        pid: 1,
        rect: Rect::new(0, 0, 1920, 1080),
        title: "game".into(),
        app: "game.exe".into(),
        category: Category::Other,
        minimized: false,
        fullscreen: true,
    });
    let fx = observe(&mut full, MORNING_8AM, 100, 0);
    assert_eq!(speak_of(&fx), Some(&Reason::Morning));
    assert_ne!(full.behavior(), Behavior::Yawn);
    full.mind.restore(Some(UnixMs(NOON + 5 * 60_000)), None);
    lock_and_unlock_at_lunch(&mut full);
    let fx = observe(&mut full, NOON + 5 * 60_000, 100, 0);
    assert!(matches!(speak_of(&fx), Some(Reason::Returned { .. })));
    assert!(!has_micro(&full, MicroId::SlowBlink));

    // Held 物理态门控：同 mono 观察保持 Held，Resumed 不触发 Yawn。
    let mut held = world();
    observe(&mut held, NOON, 100, 0);
    held.behavior.current = Behavior::Held;
    held.signals.push(Signal::Resumed {
        slept_ms: 45 * 60_000,
    });
    let fx = observe(&mut held, NOON + 45 * 60_000, 100, 0);
    assert_eq!(speak_of(&fx), Some(&Reason::Resumed { minutes: 45 }));
    assert_eq!(held.behavior(), Behavior::Held);
    assert!(!has_micro(&held, MicroId::SlowBlink));

    // support_lost 门控：同 mono 观察保持失撑宽限态，Returned 与 Resumed 均不触发短动作。
    let mut lost = world();
    observe(&mut lost, NOON, 100, 0);
    lost.support_lost = Some(SupportLost {
        since: MonoMs(100),
        last_mono: MonoMs(100),
        count: 1,
        reason: LostReason::MissingOrMoved,
        vanished: false,
    });
    lock_and_unlock_at_lunch(&mut lost);
    let fx = observe(&mut lost, NOON + 5 * 60_000, 100, 0);
    assert!(matches!(speak_of(&fx), Some(Reason::Returned { .. })));
    assert!(!has_micro(&lost, MicroId::SlowBlink));
    lost.signals.push(Signal::Resumed {
        slept_ms: 45 * 60_000,
    });
    let fx = observe(&mut lost, NOON + 60 * 60_000, 100, 0);
    assert_eq!(speak_of(&fx), Some(&Reason::Resumed { minutes: 45 }));
    assert_ne!(lost.behavior(), Behavior::Yawn);
}

#[test]
fn care_actions_and_manual_reminder_do_not_trigger_greeting_action() {
    // WorkStreak（say.with = Some(Action::Stretch)）走照顾动作分支，不触发 SlowBlink。
    let mut streak = world();
    observe(&mut streak, NOON, 0, 0);
    streak.signals.push(Signal::WorkStreak(50));
    let fx = observe(&mut streak, NOON + 50 * 60_000, 100, 0);
    assert_eq!(speak_of(&fx), Some(&Reason::WorkStreak { minutes: 50 }));
    assert!(!has_micro(&streak, MicroId::SlowBlink));

    // Water（say.with = Some(Action::Drink)）保持原照顾反应与数值下降，不改走 Yawn。
    let mut water = world();
    observe(&mut water, NOON, 0, 0);
    let thirst_before = water.needs().thirst;
    let fx = observe(&mut water, NOON + 55 * 60_000, 100, 0);
    assert_eq!(speak_of(&fx), Some(&Reason::Water));
    assert!(water.needs().thirst < thirst_before);
    assert_ne!(water.behavior(), Behavior::Yawn);
    assert!(!has_micro(&water, MicroId::SlowBlink));

    // 手动提醒（say.with = None 但非问候类 Reason）保持 Idle 且不触发 SlowBlink。
    let mut rem = world();
    let _ = rem.handle(Event::Reminders(vec![Reminder::with_schedule(
        "r1".into(),
        "吃药".into(),
        ReminderSchedule::Once {
            at_unix_ms: NOON + 1_000,
            done: false,
        },
    )]));
    observe(&mut rem, NOON, 0, 0);
    let fx = observe(&mut rem, NOON + 1_000, 100, 0);
    assert_eq!(speak_of(&fx), Some(&Reason::Reminder { id: "r1".into() }));
    assert_eq!(rem.behavior(), Behavior::Idle);
    assert!(!has_micro(&rem, MicroId::SlowBlink));
}
