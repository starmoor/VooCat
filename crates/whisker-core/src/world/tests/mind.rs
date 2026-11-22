//! World 里与心思有关的测试：午饭时段的回来、久坐提醒、睡觉时被叫醒、说话的截断。
//! 话不在内核里，这里看的是说话意图 `Effect::Speak` 带的原因，与顺手做的动作。

use super::*;
use crate::perceive::Lifecycle;

fn world() -> World {
    let work = Rect::new(0, 0, 1920, 1040);
    let mut w = World::new(Point::new(900, 752), Point::new(192, 288), work, 3);
    w.handle(Event::Layout {
        size: Point::new(192, 288),
        work,
        areas: vec![work],
        head_offset: Point::new(129, 165),
        scale: 1.0,
    });
    w
}

/// 北京时间 12:00 对应的墙钟毫秒。2026-12-15 04:00:00 UTC。
const NOON: u64 = 1_797_307_200_000;

fn observe(w: &mut World, now: u64, mono: u64, idle_ms: u64) -> Vec<Effect> {
    w.handle(Event::Observe {
        now: UnixMs(now),
        mono: MonoMs(mono),
        idle_ms,
        offset_secs: 8 * 3600,
    })
}

/// 这一拍心思交出的说话意图，带着原因。
fn speak_of(effects: &[Effect]) -> Option<&crate::mind::Reason> {
    effects.iter().find_map(|effect| match effect {
        Effect::Speak { reason, .. } => Some(reason),
        _ => None,
    })
}

#[test]
fn coming_back_at_lunch_asks_for_the_lunch_line() {
    let mut w = world();
    // 先起算，别让首次的早上好抢话。
    observe(&mut w, NOON - 3_600_000, 0, 0);
    observe(&mut w, NOON - 3_600_000 + 100, 100, 0);
    assert!(w.speech(MonoMs(100)).is_none());
    lock_and_unlock_at_lunch(&mut w);
    let effects = observe(&mut w, NOON + 5 * 60_000, 200, 0);
    // 午饭时段回来，意图说明是午饭那一种。问吃了什么的那句话由默认台词的 mod 按它挑，内核不带话。
    assert_eq!(
        speak_of(&effects),
        Some(&crate::mind::Reason::Returned {
            minutes: 95,
            back: crate::mind::Back::Lunch,
        })
    );
    assert!(
        w.speech(MonoMs(200)).is_none(),
        "内核不说话，话由运行时拿着意图去问钩子，却说了 {:?}",
        w.speech(MonoMs(200))
    );
}

/// 玩到累坏，吃饱喝足，回窝睡着。此时疲劳 90 多，只靠 `wake` 叫醒撑不过一拍。
fn asleep() -> (World, u64) {
    let mut w = world();
    observe(&mut w, NOON, 0, 0);
    observe(&mut w, NOON + 100, 100, 0);
    // 不喂的话它会先喊饿。
    for _ in 0..8 {
        let _ = w.handle(Event::Action(crate::stats::Action::Play));
    }
    let _ = w.handle(Event::Action(crate::stats::Action::Eat));
    let _ = w.handle(Event::Action(crate::stats::Action::Drink));
    let mut mono = 200;
    for _ in 0..30 {
        observe(&mut w, NOON + mono, mono, 0);
        if w.behavior() == Behavior::Sleep {
            break;
        }
        mono += 100;
    }
    assert_eq!(w.behavior(), Behavior::Sleep, "{:?}", w.needs());
    (w, mono)
}

#[test]
fn stretch_reminder_wakes_a_sleeping_cat() {
    let (mut w, start) = asleep();
    // 主人一直在工作，每秒一拍走一小时。感知层的时长每拍最多记五秒，所以要老老实实走。
    let mut woken_at = None;
    for i in 1..=3600u64 {
        let mono = start + i * 1000;
        let now = NOON + mono;
        let _ = w.handle(Event::Focus {
            exe: "VS Code".into(),
            title: "a.rs".into(),
            category: crate::apps::Category::Work,
            pid: 1,
            rect: None,
            now: UnixMs(now),
        });
        let effects = observe(&mut w, now, mono, 0);
        if let Some(reason) = speak_of(&effects)
            && !matches!(reason, crate::mind::Reason::Flavor(_))
        {
            woken_at = Some((i, w.behavior(), Some(reason.clone())));
            break;
        }
    }
    let (second, behavior, reason) = woken_at.expect("满 50 分钟该提醒起来走走");
    assert_eq!(second, 3000, "第 50 分钟那一拍");
    assert_eq!(
        reason,
        Some(crate::mind::Reason::WorkStreak { minutes: 50 })
    );
    assert_ne!(behavior, crate::behavior::Behavior::Sleep, "提醒时猫该醒着");
}

#[test]
fn a_menu_pick_after_a_long_pause_hands_out_a_speech_intent_at_once() {
    // 菜单开着的时候不走节拍。上一拍是 100 毫秒，主人想了五秒才选摸摸头：意图要随选中那一刻交出去，
    // 运行时紧接着说话，气泡就从选中的那一刻算起。等下一拍的话，截止时刻落在菜单打开前后对不上。
    let mut w = world();
    observe(&mut w, NOON, 100, 0);
    let pet = MENU_ACTIONS
        .iter()
        .position(|a| *a == crate::stats::Action::Pet)
        .unwrap();
    let effects = w.handle(Event::Menu {
        item: pet,
        now: MonoMs(5100),
    });
    assert_eq!(
        speak_of(&effects),
        Some(&crate::mind::Reason::Petted {
            action: crate::stats::Action::Pet,
        })
    );
    let Effect::Speak { ms, .. } = &effects[0] else {
        panic!("{effects:?}")
    };
    assert_eq!(*ms, 3000);
}

#[test]
fn speaking_wakes_a_sleeping_cat() {
    // 大模型隔了几秒才接话，那时猫可能已经回窝睡着。闭着眼说话不像话，说话先坐起来。
    let (mut w, start) = asleep();
    w.say("主人回来啦", MonoMs(start), 5000);
    assert_ne!(w.behavior(), Behavior::Sleep);
    assert_eq!(w.speech(MonoMs(start)), Some("主人回来啦"));
}

#[test]
fn a_speaking_cat_stays_up_until_it_finishes() {
    // 光叫醒一下没用：疲劳还在，不拦的话第二拍它就回窝，气泡对着闭眼的猫挂满五秒。
    let (mut w, mut mono) = asleep();
    w.say("主人回来啦", MonoMs(mono), 5000);
    for _ in 0..200 {
        mono += 83;
        observe(&mut w, NOON + mono, mono, 0);
        if w.speech(MonoMs(mono)).is_none() {
            break;
        }
        assert_ne!(
            w.behavior(),
            Behavior::Sleep,
            "话没说完就睡了，第 {mono} 毫秒"
        );
    }
    assert!(w.speech(MonoMs(mono)).is_none(), "五秒的话该收了");
    // 说完之后累了照常回窝。
    let mut slept = false;
    for _ in 0..600 {
        mono += 83;
        observe(&mut w, NOON + mono, mono, 0);
        if w.behavior() == Behavior::Sleep {
            slept = true;
            break;
        }
    }
    assert!(slept, "说完该回窝，现在 {:?}", w.behavior());
}

#[test]
fn reaching_the_nest_mid_sentence_does_not_sleep() {
    // 累坏的猫正在回窝的路上话来了。走到窝门口话还没说完，也不趴下。
    let mut w = world();
    w.behavior.nest = Point::new(800, 752);
    w.stats.apply_deltas(&[crate::stats::Delta {
        stat: crate::stats::Stat::Fatigue,
        amount: 80.0,
    }]);
    let mut mono = 0;
    for _ in 0..20 {
        observe(&mut w, NOON + mono, mono, 0);
        if w.behavior() == Behavior::Walk {
            break;
        }
        mono += 100;
    }
    assert_eq!(w.behavior(), Behavior::Walk);
    w.say("主人回来啦", MonoMs(mono), 5000);
    let (mut sat_at_nest, mut slept_early) = (false, false);
    for _ in 0..200 {
        mono += 83;
        observe(&mut w, NOON + mono, mono, 0);
        if w.speech(MonoMs(mono)).is_none() {
            break;
        }
        // 行为层判“走到”的容差是 6 像素，猫会停在窝边一点点上。
        let at_nest = (w.pos.x - w.behavior.nest.x).abs() <= 6 && w.pos.y == w.behavior.nest.y;
        sat_at_nest |= at_nest && w.behavior() == Behavior::Idle;
        slept_early |= w.behavior() == Behavior::Sleep;
    }
    // 窝在一百像素外，一秒多就走到，那时话才说了四分之一。
    assert!(
        sat_at_nest,
        "话说完之前该走到窝坐着，现在 {:?} {:?}",
        w.pos,
        w.behavior()
    );
    assert!(!slept_early, "话没说完就睡了");
}

#[test]
fn petting_from_the_menu_makes_the_cat_happy_and_speak() {
    let mut w = world();
    observe(&mut w, NOON, 0, 0);
    observe(&mut w, NOON + 100, 100, 0);
    let before = w.needs().happiness;
    assert_eq!(MENU_ITEMS[MENU_QUIT], "退出 VooCat");
    let item = MENU_ACTIONS
        .iter()
        .position(|a| *a == crate::stats::Action::Pet)
        .unwrap();
    let effects = w.handle(Event::Menu {
        item,
        now: MonoMs(100),
    });
    assert!(w.needs().happiness > before);
    assert_eq!(
        speak_of(&effects),
        Some(&crate::mind::Reason::Petted {
            action: crate::stats::Action::Pet,
        })
    );
}

/// 冷却期略长一点，排除是冷却期挡住了第二句。
const AFTER_GAP_MS: u64 = 46_000;

/// 12:05 解锁，10:35 锁的屏。
fn lock_and_unlock_at_lunch(w: &mut World) {
    let _ = w.handle(Event::Lifecycle {
        what: Lifecycle::Lock,
        now: UnixMs(NOON - 90 * 60_000),
    });
    let _ = w.handle(Event::Lifecycle {
        what: Lifecycle::Unlock,
        now: UnixMs(NOON + 5 * 60_000),
    });
}

#[test]
fn a_signal_is_answered_once_even_if_nobody_drains() {
    let mut w = world();
    observe(&mut w, NOON - 3_600_000, 0, 0);
    lock_and_unlock_at_lunch(&mut w);
    let first = observe(&mut w, NOON + 5 * 60_000, 10_000, 0);
    assert_eq!(
        speak_of(&first),
        Some(&crate::mind::Reason::Returned {
            minutes: 95,
            back: crate::mind::Back::Lunch,
        })
    );
    // 运行时没来取信号，下一拍同一个 Returned 还在积压里。墙钟拨过冷却期，
    // 喝水提醒也先记成刚说过，这一拍再开口就只能是同一个信号被回答了两次。
    w.mind.restore(Some(UnixMs(NOON + 5 * 60_000)), None);
    let later = NOON + 5 * 60_000 + AFTER_GAP_MS;
    let again = observe(&mut w, later, 20_000, 0);
    assert!(
        speak_of(&again).is_none(),
        "同一个信号不该回答两次，却交出了 {again:?}"
    );
}

#[test]
fn signals_wait_for_the_mind_when_a_step_has_no_observe() {
    let mut w = world();
    observe(&mut w, NOON - 3_600_000, 0, 0);
    lock_and_unlock_at_lunch(&mut w);
    // 真实的解锁来自窗口消息，那一轮多半还没到帧点，没有现状事件。运行时这时来取信号，
    // 不能把心思还没看过的拿走，否则解锁的招呼永远说不出来。
    assert!(w.take_signals().is_empty());
    let effects = observe(&mut w, NOON + 5 * 60_000, 10_000, 0);
    assert!(
        matches!(
            speak_of(&effects),
            Some(crate::mind::Reason::Returned {
                back: crate::mind::Back::Lunch,
                ..
            })
        ),
        "{effects:?}"
    );
    // 心思看过之后才轮到运行时取，取走就不重复。
    let signals = w.take_signals();
    assert!(
        signals.iter().any(|s| matches!(s, Signal::Returned(_))),
        "{signals:?}"
    );
    assert!(w.take_signals().is_empty());
}

#[test]
fn speech_intent_is_exposed_with_a_reason() {
    let mut w = world();
    observe(&mut w, NOON - 3_600_000, 0, 0);
    lock_and_unlock_at_lunch(&mut w);
    let effects = w.handle(Event::Observe {
        now: UnixMs(NOON + 5 * 60_000),
        mono: MonoMs(200),
        idle_ms: 0,
        offset_secs: 8 * 3600,
    });
    let intent = effects.iter().find_map(|e| match e {
        Effect::Speak { text, reason, .. } => Some((text.clone(), reason.clone())),
        _ => None,
    });
    let (text, reason) = intent.expect("说话意图要作为效果交出去");
    assert_eq!(
        reason,
        crate::mind::Reason::Returned {
            minutes: 95,
            back: crate::mind::Back::Lunch,
        }
    );
    // 内核不带话，气泡是空的：运行时拿着意图去问 speech 钩子，有话才说。
    assert!(text.is_empty(), "{text}");
    assert_eq!(w.speech(MonoMs(200)), None);
}

#[test]
fn menu_indexes_outside_the_actions_do_nothing() {
    let mut w = world();
    observe(&mut w, NOON, 0, 0);
    observe(&mut w, NOON + 100, 100, 0);
    // 调试面板、再看一次开箱、设置与退出的下标排在全部动作之后，动作的下标永远碰不到它们。
    assert_eq!(MENU_DEBUG, MENU_ACTIONS.len());
    assert_eq!(MENU_REPLAY_ONBOARD, MENU_DEBUG + 1);
    assert_eq!(MENU_SETTINGS, MENU_REPLAY_ONBOARD + 1);
    assert_eq!(MENU_QUIT, MENU_SETTINGS + 1);
    assert_eq!(MENU_ITEMS.len(), MENU_ACTIONS.len() + 4);
    assert_eq!(
        w.handle(Event::Menu {
            item: MENU_DEBUG,
            now: MonoMs(100)
        }),
        vec![Effect::ShowDebug]
    );
    assert_eq!(
        w.handle(Event::Menu {
            item: MENU_REPLAY_ONBOARD,
            now: MonoMs(100)
        }),
        vec![Effect::ReplayOnboard]
    );
    assert_eq!(
        w.handle(Event::Menu {
            item: MENU_SETTINGS,
            now: MonoMs(100)
        }),
        vec![Effect::ShowSettings]
    );
    let before = w.snapshot();
    for item in [MENU_ITEMS.len(), MENU_ITEMS.len() + 1, usize::MAX] {
        assert!(
            w.handle(Event::Menu {
                item,
                now: MonoMs(100)
            })
            .is_empty()
        );
    }
    assert_eq!(w.snapshot(), before);
    assert!(w.speech(MonoMs(100)).is_none());
}

#[test]
fn snapshot_round_trips() {
    let mut w = world();
    let _ = w.handle(Event::Action(crate::stats::Action::Snack));
    let snap = w.snapshot();
    let mut fresh = world();
    assert_ne!(fresh.snapshot(), snap);
    fresh.restore(snap.clone());
    assert_eq!(fresh.snapshot(), snap);
}

#[test]
fn long_catch_up_does_not_nag_about_water_on_startup() {
    let mut w = world();
    // 昨天下午提醒过喝水，存档把这一笔带了回来。
    w.mind.restore(Some(UnixMs(NOON - 20 * 3_600_000)), None);
    let _ = w.handle(Event::CatchUp {
        elapsed_ms: 3_600_000,
    });
    let effects = observe(&mut w, NOON, 0, 0);
    assert!(
        speak_of(&effects).is_none(),
        "睡了一觉醒来不该拿昨天的旧账催喝水，却交出了 {effects:?}"
    );
    // 从主人回来的这一刻重新起算，一个间隔后照常提醒，猫自己也喝一口。
    let thirst = w.needs().thirst;
    let effects = observe(&mut w, NOON + 55 * 60_000, 1000, 0);
    assert_eq!(
        speak_of(&effects),
        Some(&crate::mind::Reason::Water),
        "{effects:?}"
    );
    assert!(w.needs().thirst < thirst, "提醒喝水时猫自己也该喝");
}

#[test]
fn catch_up_advances_stats_as_sleep() {
    let mut w = world();
    let before = w.needs().hunger;
    let _ = w.handle(Event::CatchUp {
        elapsed_ms: 4 * 3_600_000,
    });
    assert!(w.needs().hunger > before, "睡四小时也会饿");
    let fatigue = w.needs().fatigue;
    assert!(
        fatigue > 0.0 && fatigue < 8.0,
        "腺苷指数清除四小时后应显著下降并保留合理余量: {fatigue}"
    );
}
