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
fn adenosine_accumulation_distinguishes_late_night_afternoon_and_morning() {
    let run_awake_hour = |hour: Option<u8>| {
        let mut w = base_world();
        if let Some(h) = hour {
            w.handle(Event::LocalHour { hour: h });
        }
        for step in 0..=720u64 {
            let t = step * 5_000;
            w.behavior.set_awake_ms_for_test(0);
            w.handle(Event::Observe {
                now: UnixMs(t),
                mono: MonoMs(t),
                idle_ms: 0,
                offset_secs: 0,
            });
            assert_ne!(w.behavior(), Behavior::Sleep, "hour={hour:?} 不应提前入睡");
        }
        w.needs().fatigue
    };

    let late = run_awake_hour(Some(2));
    let evening = run_awake_hour(Some(20));
    let afternoon = run_awake_hour(Some(14));
    let neutral = run_awake_hour(Some(12));
    let unset = run_awake_hour(None);
    let morning = run_awake_hour(Some(9));

    assert!(
        late > evening && evening > afternoon && afternoon > neutral && neutral > morning,
        "late={late}, evening={evening}, afternoon={afternoon}, neutral={neutral}, morning={morning}"
    );
    assert!(
        (unset - neutral).abs() < 1e-4,
        "unset={unset}, neutral={neutral}"
    );
}

#[test]
fn adenosine_catch_up_slices_by_local_hour_and_retains_residual() {
    const HOUR_MS: u64 = 3_600_000;
    let catch_up = |hour: Option<u8>, ms: u64| {
        let mut w = base_world();
        if let Some(h) = hour {
            w.handle(Event::LocalHour { hour: h });
        }
        patch_fatigue(&mut w, 80.0);
        w.handle(Event::CatchUp { elapsed_ms: ms });
        w.needs().fatigue
    };

    // 结束于 04:00 覆盖 00–04（深夜深清除），结束于 11:00 覆盖 07–11（上午浅清除）。
    let late_4h = catch_up(Some(4), 4 * HOUR_MS);
    let morning_4h = catch_up(Some(11), 4 * HOUR_MS);
    assert!(late_4h > 0.0 && late_4h < morning_4h && morning_4h < 80.0);

    // 跨相位非整小时切片：结束于 08:00 的 90 分钟 = 30m(06:00 Dawn, 1.05) + 60m(07:00 Morning, 0.85)。
    let sliced = catch_up(Some(8), 90 * 60_000);
    let expected = 80.0 * (-0.5f32 * 1.05 / 3.2).exp() * (-0.85f32 / 3.2).exp();
    assert!(
        (sliced - expected).abs() < 0.05,
        "sliced={sliced}, expected={expected}"
    );

    // 小憩 vs 深睡清除区分且均保留合理余量。
    let nap = catch_up(None, 30 * 60_000);
    let deep = catch_up(None, 8 * HOUR_MS);
    assert!(
        80.0 > nap && nap > deep && deep > 0.0,
        "nap={nap}, deep={deep}"
    );
}

#[test]
fn adenosine_sleep_pressure_drives_yawn_and_shortens_awake_budget() {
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
        let win = WindowInfo {
            id: 43,
            pid: 4300,
            rect: Rect::new(400, 760, 500, 200),
            title: "note".into(),
            app: "editor.exe".into(),
            category: Category::Other,
            minimized: false,
            fullscreen: false,
        };
        w.handle(Event::Windows(vec![win]));
        for t in [1000u64, 5000] {
            w.handle(Event::Observe {
                now: UnixMs(t),
                mono: MonoMs(t),
                idle_ms: 0,
                offset_secs: 0,
            });
        }
        w.behavior.force_wander_due();
        let now = MonoMs(10_000);

        // 疲劳 <= 35 时腺苷睡眠压力为 0；动态模式下 effective_lively 从 fatigue > 25 起自发衰减。
        patch_fatigue(&mut w, 20.0);
        let y20 = slot_weight(&w, now, AmbientAction::Yawn);
        let wk20 = slot_weight(&w, now, AmbientAction::Walk);
        let jp20 = slot_weight(&w, now, AmbientAction::Jump);
        patch_fatigue(&mut w, 25.0);
        assert!((slot_weight(&w, now, AmbientAction::Yawn) - y20).abs() < 1e-6);
        patch_fatigue(&mut w, 35.0);
        let y35 = slot_weight(&w, now, AmbientAction::Yawn);
        if use_fixed {
            assert!((y35 - y20).abs() < 1e-6);
        } else {
            assert!(y35 >= y20);
        }

        // 高疲劳（55.0，仍低于中性入睡阈值 70.0）推高哈欠并压低散步/跳跃。
        patch_fatigue(&mut w, 55.0);
        assert!(
            slot_weight(&w, now, AmbientAction::Yawn) > y20,
            "use_fixed={use_fixed}"
        );
        assert!(
            slot_weight(&w, now, AmbientAction::Walk) < wk20,
            "use_fixed={use_fixed}"
        );
        assert!(
            slot_weight(&w, now, AmbientAction::Jump) < jp20,
            "use_fixed={use_fixed}"
        );
    }

    // 疲劳 60（< 中性阈值 70）通过缩短有效清醒预算，让同一 awake_ms 下提前入睡。
    let mut rested = base_world();
    let mut tired = base_world();
    let base_budget = rested.effective_awake_budget_ms();
    let probe_awake = base_budget * 85 / 100;
    patch_fatigue(&mut rested, 20.0);
    patch_fatigue(&mut tired, 60.0);
    rested.behavior.set_awake_ms_for_test(probe_awake);
    tired.behavior.set_awake_ms_for_test(probe_awake);
    let (mut rested_slept, mut tired_slept) = (false, false);
    for step in 1..=120u64 {
        let t = step * 100;
        for (w, flag) in [
            (&mut rested, &mut rested_slept),
            (&mut tired, &mut tired_slept),
        ] {
            w.handle(Event::Observe {
                now: UnixMs(t),
                mono: MonoMs(t),
                idle_ms: 0,
                offset_secs: 0,
            });
            w.handle(Event::Tick { now: MonoMs(t) });
            if w.behavior() == Behavior::Sleep {
                *flag = true;
            }
        }
    }
    assert!(tired_slept, "高睡眠压力应缩短清醒预算并触发入睡");
    assert!(!rested_slept, "低疲劳猫在同一清醒时长下应保持清醒");
}

#[test]
fn request_quit_picks_deterministic_depart_theme_by_local_hour_and_seed() {
    use crate::depart::DepartTheme;
    use crate::stage_prop::PropKind;

    let work = Rect::new(0, 0, 1920, 1040);
    for hour in [None, Some(2u8), Some(14), Some(23)] {
        for seed in [1u64, 7, 42, 99] {
            let now = MonoMs(12_345 + seed * 17);
            let mut w = World::new(
                Point::new(500, 1040 - 288),
                Point::new(192, 288),
                work,
                seed,
            );
            if let Some(h) = hour {
                w.handle(Event::LocalHour { hour: h });
            }
            w.handle(Event::RequestQuit {
                reason: "test".into(),
                now,
            });
            let expected = DepartTheme::pick(hour, seed ^ now.0).prop_kind();
            let got = w.stage_prop().expect("depart stage prop").kind;
            assert_eq!(got, expected, "hour={hour:?}, seed={seed}");
        }
    }

    // 夜间（02:00）统计倾向钻猫窝，且三种主题均可命中。
    let (mut bed, mut door, mut cardboard) = (0u32, 0u32, 0u32);
    for seed in 0..120u64 {
        let mut w = World::new(
            Point::new(500, 1040 - 288),
            Point::new(192, 288),
            work,
            seed,
        );
        w.handle(Event::LocalHour { hour: 2 });
        w.handle(Event::RequestQuit {
            reason: "test".into(),
            now: MonoMs(500),
        });
        match w.stage_prop().expect("prop").kind {
            PropKind::DepartBed => bed += 1,
            PropKind::Door => door += 1,
            PropKind::DepartBox => cardboard += 1,
            other => panic!("unexpected depart prop: {other:?}"),
        }
    }
    assert!(
        bed > door && bed > cardboard && door > 0 && cardboard > 0,
        "{bed}/{door}/{cardboard}"
    );
}
