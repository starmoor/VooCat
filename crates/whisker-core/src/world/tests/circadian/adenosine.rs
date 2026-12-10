//! 腺苷睡眠压力累积、离线追赶切片、哈欠/预算调制与退出主题选择的回归测试。

use super::*;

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
