//! 内置 `default-lines/init.lua` 台词池完整性（全池 `>= 3` 句）与防连续重复抽取校验。

use std::collections::HashSet;

use whisker_core::{
    behavior::DayPhase,
    mind::{Back, FlavorReason, Reason},
    stats::Action,
    time::MonoMs,
};

use super::{App, builtin::with_bundled, local_parts};

fn pin_local_hour(app: &mut App, hour: u32, minute: u32) {
    let (_, now) = local_parts(app.clock.unix(), 0);
    let secs = hour * 3600 + minute * 60;
    let offset = ((i64::from(secs) - i64::from(now.0)).rem_euclid(86_400)) as i32;
    app.clock_override = Some((offset, MonoMs(u64::MAX)));
}

fn assert_pool_ge_3_and_no_consecutive_repeat(app: &mut App, label: &str, reason: &Reason) {
    let mut seen = HashSet::new();
    let mut prev: Option<String> = None;
    for step in 0..48 {
        let line = app
            .mod_speech(reason, "")
            .unwrap_or_else(|| panic!("{label} 第 {step} 次返回 None"));
        assert!(!line.trim().is_empty(), "{label} 不得返回空台词");
        if let Some(last) = prev.as_deref() {
            assert_ne!(
                last,
                line.as_str(),
                "{label} 第 {step} 次连续重复返回同一句：{line}"
            );
        }
        prev = Some(line.clone());
        seen.insert(line);
    }
    assert!(
        seen.len() >= 3,
        "{label} 独立台词数不足 3 句（实际 {} 句）：{seen:?}",
        seen.len()
    );
}

#[test]
fn id40_all_default_lines_pools_have_at_least_three_entries_and_never_repeat_consecutively() {
    let (mut app, rx) = with_bundled();
    assert_eq!(app.world.day_phase(), DayPhase::Neutral);

    // 1. 全部 21 个 lines 台词池（含 10 个主原因 + 11 个风味台词）。
    let base_reasons: Vec<(&str, Reason)> = vec![
        ("lines.water", Reason::Water),
        ("lines.work_streak", Reason::WorkStreak { minutes: 50 }),
        (
            "lines.returned_lunch",
            Reason::Returned {
                minutes: 60,
                back: Back::Lunch,
            },
        ),
        (
            "lines.returned_dinner",
            Reason::Returned {
                minutes: 60,
                back: Back::Dinner,
            },
        ),
        (
            "lines.returned_long",
            Reason::Returned {
                minutes: 240,
                back: Back::Long,
            },
        ),
        (
            "lines.returned",
            Reason::Returned {
                minutes: 5,
                back: Back::Short,
            },
        ),
        ("lines.morning", Reason::Morning),
        ("lines.resumed", Reason::Resumed { minutes: 60 }),
        ("lines.hungry", Reason::Hungry),
        ("lines.thirsty", Reason::Thirsty),
    ];
    for (label, reason) in &base_reasons {
        assert_pool_ge_3_and_no_consecutive_repeat(&mut app, label, reason);
    }
    for flavor in FlavorReason::ALL {
        let label = format!("lines.{}", flavor.key());
        assert_pool_ge_3_and_no_consecutive_repeat(&mut app, &label, &Reason::Flavor(flavor));
    }

    // 2. 全部 6 个 reactions 互动池（含 misc 兜底）。
    let reaction_actions = [
        ("reactions.pet", Action::Pet),
        ("reactions.eat", Action::Eat),
        ("reactions.drink", Action::Drink),
        ("reactions.play", Action::Play),
        ("reactions.snack", Action::Snack),
        ("reactions.misc", Action::Stretch),
    ];
    for (label, action) in reaction_actions {
        assert_pool_ge_3_and_no_consecutive_repeat(&mut app, label, &Reason::Petted { action });
    }

    // 3. 全部 5 个 phase_lines 昼夜时段覆写池。
    let mut last_tick = None;
    pin_local_hour(&mut app, 2, 10);
    app.step(&rx, &mut last_tick).unwrap();
    assert_eq!(app.world.day_phase(), DayPhase::LateNight);
    assert_pool_ge_3_and_no_consecutive_repeat(
        &mut app,
        "phase.late_night.yawn",
        &Reason::Flavor(FlavorReason::Yawn),
    );
    assert_pool_ge_3_and_no_consecutive_repeat(
        &mut app,
        "phase.late_night.returned",
        &Reason::Returned {
            minutes: 5,
            back: Back::Short,
        },
    );
    assert_pool_ge_3_and_no_consecutive_repeat(
        &mut app,
        "phase.late_night.work_streak",
        &Reason::WorkStreak { minutes: 50 },
    );

    pin_local_hour(&mut app, 6, 0);
    app.step(&rx, &mut last_tick).unwrap();
    assert_eq!(app.world.day_phase(), DayPhase::Dawn);
    assert_pool_ge_3_and_no_consecutive_repeat(&mut app, "phase.dawn.morning", &Reason::Morning);

    pin_local_hour(&mut app, 9, 0);
    app.step(&rx, &mut last_tick).unwrap();
    assert_eq!(app.world.day_phase(), DayPhase::Morning);
    assert_pool_ge_3_and_no_consecutive_repeat(
        &mut app,
        "phase.morning.returned",
        &Reason::Returned {
            minutes: 5,
            back: Back::Short,
        },
    );
}
