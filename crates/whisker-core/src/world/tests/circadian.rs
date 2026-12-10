//! ID-03 昼夜节律与作息偏好回归测试。

use crate::{
    apps::Category,
    behavior::{AmbientAction, Behavior, DayPhase},
    event::Event,
    geom::{Point, Rect},
    perceive::WindowInfo,
    time::{MonoMs, UnixMs},
    world::{DebugOverrides, DebugPatch, World},
};

mod adenosine;

fn base_world() -> World {
    let work = Rect::new(0, 0, 1920, 1040);
    let mut w = World::new(Point::new(500, 1040 - 288), Point::new(192, 288), work, 7);
    w.handle(Event::Layout {
        size: Point::new(192, 288),
        work,
        areas: vec![work],
        head_offset: Point::new(129, 165),
        scale: 1.0,
    });
    w
}

fn slot_weight(w: &World, now: MonoMs, action: AmbientAction) -> f32 {
    let pool = w.ambient_pool_debug(now);
    let slot = pool
        .slots
        .iter()
        .find(|s| s.action == action)
        .expect("slot exists");
    assert!(
        slot.eligible,
        "{action:?} should be eligible: {}",
        slot.reason
    );
    slot.effective_weight
}

fn patch_fatigue(w: &mut World, fatigue: f32) {
    let mut needs = w.needs();
    needs.fatigue = fatigue;
    w.apply_debug_patch(DebugPatch {
        needs,
        personality: w.personality(),
        age_months: w.age_months(),
        pos: None,
        overrides: w.debug_overrides(),
    });
}

#[test]
fn unset_local_hour_defaults_to_neutral_and_invalid_hour_falls_back() {
    let mut w = base_world();
    assert_eq!(w.local_hour(), None);
    assert_eq!(w.day_phase(), DayPhase::Neutral);
    let base_budget = w.effective_awake_budget_ms();
    let base_yawn = slot_weight(&w, MonoMs(10_000), AmbientAction::Yawn);

    // 显式设为中性时段（14:00）与未注入默认态完全一致。
    w.handle(Event::LocalHour { hour: 14 });
    assert_eq!(w.local_hour(), Some(14));
    assert_eq!(w.day_phase(), DayPhase::Neutral);
    assert_eq!(w.effective_awake_budget_ms(), base_budget);
    assert!((slot_weight(&w, MonoMs(10_000), AmbientAction::Yawn) - base_yawn).abs() < 1e-6);

    // 越界小时输入安全回退到中性态，绝不 panic。
    w.handle(Event::LocalHour { hour: 24 });
    assert_eq!(w.local_hour(), None);
    assert_eq!(w.day_phase(), DayPhase::Neutral);
    w.handle(Event::LocalHour { hour: 255 });
    assert_eq!(w.local_hour(), None);
    assert_eq!(w.day_phase(), DayPhase::Neutral);
}

#[test]
fn circadian_modulates_awake_budget_and_sleep_onset() {
    let mut w = base_world();
    let neutral_budget = w.effective_awake_budget_ms();

    w.handle(Event::LocalHour { hour: 2 });
    assert_eq!(w.day_phase(), DayPhase::LateNight);
    let late_budget = w.effective_awake_budget_ms();

    w.handle(Event::LocalHour { hour: 23 });
    assert_eq!(w.day_phase(), DayPhase::LateNight);
    assert_eq!(w.effective_awake_budget_ms(), late_budget);

    w.handle(Event::LocalHour { hour: 9 });
    assert_eq!(w.day_phase(), DayPhase::Morning);
    let morning_budget = w.effective_awake_budget_ms();

    assert!(
        late_budget < neutral_budget && neutral_budget < morning_budget,
        "expected late({late_budget}) < neutral({neutral_budget}) < morning({morning_budget})"
    );

    // 中等疲劳（65.0，位于深夜阈值 62.0 与中性阈值 70.0 / 上午阈值 74.0 之间）：
    // 深夜会触发回窝睡觉，而上午仍保持清醒。
    let set_fatigue = |w: &mut World, fatigue: f32| {
        let mut needs = w.needs();
        needs.fatigue = fatigue;
        w.apply_debug_patch(DebugPatch {
            needs,
            personality: w.personality(),
            age_months: w.age_months(),
            pos: None,
            overrides: w.debug_overrides(),
        });
    };
    let mut late_world = base_world();
    late_world.handle(Event::LocalHour { hour: 1 });
    set_fatigue(&mut late_world, 65.0);
    let mut morning_world = base_world();
    morning_world.handle(Event::LocalHour { hour: 9 });
    set_fatigue(&mut morning_world, 65.0);

    let mut late_slept = false;
    let mut morning_slept = false;
    for step in 1..=120u64 {
        let t = step * 100;
        late_world.handle(Event::Observe {
            now: UnixMs(t),
            mono: MonoMs(t),
            idle_ms: 0,
            offset_secs: 0,
        });
        late_world.handle(Event::Tick { now: MonoMs(t) });
        if late_world.behavior() == Behavior::Sleep {
            late_slept = true;
        }

        morning_world.handle(Event::Observe {
            now: UnixMs(t),
            mono: MonoMs(t),
            idle_ms: 0,
            offset_secs: 0,
        });
        morning_world.handle(Event::Tick { now: MonoMs(t) });
        if morning_world.behavior() == Behavior::Sleep {
            morning_slept = true;
        }
    }
    assert!(late_slept, "深夜疲劳 65 应触发犯困入睡");
    assert!(!morning_slept, "上午疲劳 65 应保持清醒");
}

#[test]
fn circadian_modulates_yawn_and_activity_weights_in_fixed_and_dynamic_modes() {
    for use_fixed in [true, false] {
        let mut w = base_world();
        w.apply_debug_patch(DebugPatch {
            needs: w.needs(),
            personality: w.personality(),
            age_months: w.age_months(),
            pos: None,
            overrides: DebugOverrides {
                use_fixed_action_weights: use_fixed,
                ..DebugOverrides::default()
            },
        });
        // 放一个稳定窗口平台并让散步就绪，使 Walk/Jump/Yawn 同时进入候选池。
        let win = WindowInfo {
            id: 42,
            pid: 4200,
            rect: Rect::new(400, 760, 500, 200),
            title: "note".into(),
            app: "editor.exe".into(),
            category: Category::Other,
            minimized: false,
            fullscreen: false,
        };
        w.handle(Event::Windows(vec![win]));
        w.handle(Event::Observe {
            now: UnixMs(1000),
            mono: MonoMs(1000),
            idle_ms: 0,
            offset_secs: 0,
        });
        w.handle(Event::Observe {
            now: UnixMs(5000),
            mono: MonoMs(5000),
            idle_ms: 0,
            offset_secs: 0,
        });
        w.behavior.force_wander_due();
        let now = MonoMs(10_000);

        w.handle(Event::LocalHour { hour: 2 });
        let late_yawn = slot_weight(&w, now, AmbientAction::Yawn);
        let late_walk = slot_weight(&w, now, AmbientAction::Walk);
        let late_jump = slot_weight(&w, now, AmbientAction::Jump);

        w.handle(Event::LocalHour { hour: 14 });
        let neutral_yawn = slot_weight(&w, now, AmbientAction::Yawn);
        let neutral_walk = slot_weight(&w, now, AmbientAction::Walk);
        let neutral_jump = slot_weight(&w, now, AmbientAction::Jump);

        w.handle(Event::LocalHour { hour: 9 });
        let morning_yawn = slot_weight(&w, now, AmbientAction::Yawn);
        let morning_walk = slot_weight(&w, now, AmbientAction::Walk);
        let morning_jump = slot_weight(&w, now, AmbientAction::Jump);

        assert!(
            late_yawn > neutral_yawn && neutral_yawn > morning_yawn,
            "use_fixed={use_fixed}: yawn late({late_yawn}) > neutral({neutral_yawn}) > morning({morning_yawn})"
        );
        assert!(
            morning_walk > neutral_walk && neutral_walk > late_walk,
            "use_fixed={use_fixed}: walk morning({morning_walk}) > neutral({neutral_walk}) > late({late_walk})"
        );
        assert!(
            morning_jump > neutral_jump && neutral_jump > late_jump,
            "use_fixed={use_fixed}: jump morning({morning_jump}) > neutral({neutral_jump}) > late({late_jump})"
        );
    }
}

#[test]
fn local_hour_jumps_do_not_break_mono_monotonicity() {
    let mut w = base_world();
    let hours = [2u8, 14, 23, 0, 9, 5, 20, 3];
    let mut mono = 100u64;
    let mut prev_last_mono = MonoMs(0);

    for hour in hours {
        let fx = w.handle(Event::LocalHour { hour });
        assert!(fx.is_empty(), "LocalHour 不应直接产生副作用");
        assert_eq!(w.local_hour(), Some(hour));

        mono += 200;
        // 即使墙钟 UnixMs 往回跳，单调时钟与冷却也绝不受影响。
        w.handle(Event::Observe {
            now: UnixMs(1_000_000u64.saturating_sub(u64::from(hour) * 1000)),
            mono: MonoMs(mono),
            idle_ms: 0,
            offset_secs: 0,
        });
        w.handle(Event::Tick { now: MonoMs(mono) });
        let cur_mono = w.last_mono.expect("last_mono tracked");
        assert!(
            cur_mono >= prev_last_mono,
            "last_mono 必须单调不减: {cur_mono:?} < {prev_last_mono:?}"
        );
        prev_last_mono = cur_mono;
    }
}
