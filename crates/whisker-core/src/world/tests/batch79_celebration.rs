//! Batch 79 纪念日轻庆祝信号内核单测：验证 `CelebrationCueState` 生命周期包络、极端 `dt` 数值有限性、防连发及全部静默/隐私/退出门控无残留回收。

use super::*;

fn fresh_world(seed: u64) -> World {
    World::new(
        Point::new(100, 792),
        Point::new(192, 288),
        Rect::new(0, 0, 1920, 1080),
        seed,
    )
}

fn assert_unit_finite(val: f32, label: &str) {
    assert!(val.is_finite(), "{label} 必须有限，实际={val}");
    assert!(
        (0.0..=1.0).contains(&val),
        "{label} 必须落在 [0.0, 1.0]，实际={val}"
    );
}

#[test]
fn celebration_cue_lifecycle_advances_and_returns_to_none() {
    let mut state = CelebrationCueState::new();
    assert!(state.snapshot().is_none());

    assert!(state.trigger(0x2026_1222));
    // 0ms：起始淡入。
    let s0 = state.snapshot().expect("触发后 0ms 应有快照");
    assert_eq!(s0.seed, 0x2026_1222);
    assert_eq!(s0.phase, 0.0);
    assert_eq!(s0.intensity, 0.0);

    // 400ms：已过 320ms 淡入，进入稳态 1.0。
    state.tick(400);
    let s400 = state.snapshot().expect("400ms 应处于稳态播放");
    assert!((s400.phase - 400.0 / CELEBRATION_CUE_DURATION_MS as f32).abs() < 1e-4);
    assert!((s400.intensity - 1.0).abs() < 1e-4);

    // 1600ms：中段稳态 0.5 / 1.0。
    state.tick(1_200);
    let s1600 = state.snapshot().expect("1600ms 应处于播放中段");
    assert!((s1600.phase - 0.5).abs() < 1e-4);
    assert!((s1600.intensity - 1.0).abs() < 1e-4);

    // 3200ms：到期自动归零回落 None。
    state.tick(1_600);
    assert!(state.snapshot().is_none());

    // 播放结束前可正常验证淡出段，结束后支持 cancel 幂等。
    assert!(state.trigger(77));
    state.tick(CELEBRATION_CUE_DURATION_MS - CELEBRATION_FADE_OUT_MS / 2);
    let fade_out = state.snapshot().expect("淡出段应仍可见");
    assert!(fade_out.intensity > 0.0 && fade_out.intensity < 1.0);
    state.cancel();
    assert!(state.snapshot().is_none());
    state.cancel();
    assert!(state.snapshot().is_none());
}

#[test]
fn celebration_cue_extreme_dt_stays_finite_and_bounded() {
    let dts = [0u64, 1, 60_000, u64::MAX];
    for dt in dts {
        let mut state = CelebrationCueState::new();
        assert!(state.trigger(1234));
        state.tick(dt);
        if let Some(s) = state.snapshot() {
            assert_unit_finite(s.phase, "phase");
            assert_unit_finite(s.intensity, "intensity");
        }
    }

    // 多步累加极端 dt（包含 u64::MAX）不得溢出或出现 NaN/Inf。
    let mut state = CelebrationCueState::new();
    assert!(state.trigger(5678));
    state.tick(0);
    state.tick(1);
    state.tick(u64::MAX);
    assert!(state.snapshot().is_none());
}

#[test]
fn celebration_cue_ignores_duplicate_trigger_while_active() {
    let mut state = CelebrationCueState::new();
    assert!(state.trigger(101));
    state.tick(800);
    let before = state.snapshot().expect("播放中应有快照");

    // 重复触发必须被忽略，不重置进度也不覆盖原 seed。
    assert!(!state.trigger(202));
    let after = state.snapshot().expect("重复触发后仍保持原播放态");
    assert_eq!(after.seed, before.seed);
    assert_eq!(after.phase, before.phase);
    assert_eq!(after.intensity, before.intensity);

    // 播放完毕后允许再次触发新 seed。
    state.tick(CELEBRATION_CUE_DURATION_MS);
    assert!(state.snapshot().is_none());
    assert!(state.trigger(303));
    assert_eq!(state.snapshot().map(|s| s.seed), Some(303));
}

#[test]
fn celebration_cue_gates_suppress_immediately_without_resurrection() {
    enum GateCase {
        PasswordFocus,
        DoNotDisturb,
        DragHeld,
        Departing,
    }

    let cases = [
        GateCase::PasswordFocus,
        GateCase::DoNotDisturb,
        GateCase::DragHeld,
        GateCase::Departing,
    ];

    for (idx, gate) in cases.into_iter().enumerate() {
        let mut w = fresh_world(7900 + idx as u64);
        let mut state = CelebrationCueState::new();
        assert!(w.trigger_celebration_cue(&mut state, 900 + idx as u32));
        w.tick_celebration_cue(&mut state, 500);
        assert!(w.celebration_cue_snapshot(&state).is_some());

        match gate {
            GateCase::PasswordFocus => {
                let _ = w.handle(Event::PasswordFocus {
                    focused: true,
                    now: MonoMs(1_000),
                });
            }
            GateCase::DoNotDisturb => {
                w.set_do_not_disturb(true);
            }
            GateCase::DragHeld => {
                let _ = w.handle(Event::DragStart {
                    pos: Point::new(150, 850),
                });
            }
            GateCase::Departing => {
                let _ = w.handle(Event::RequestQuit {
                    reason: "batch79_gate".into(),
                    now: MonoMs(1_000),
                });
                assert!(w.is_departing());
            }
        }

        // 无需等待下一拍，对外快照必须即时返回 None。
        assert!(w.celebration_cue_snapshot(&state).is_none());
        // 门控期间新触发也必须拒绝。
        assert!(!w.trigger_celebration_cue(&mut state, 999));

        // 推进一拍后内部状态被清空，恢复门控后不复活旧动画。
        w.tick_celebration_cue(&mut state, 100);
        match gate {
            GateCase::PasswordFocus => {
                let _ = w.handle(Event::PasswordFocus {
                    focused: false,
                    now: MonoMs(1_200),
                });
                assert!(w.celebration_cue_snapshot(&state).is_none());
            }
            GateCase::DoNotDisturb => {
                w.set_do_not_disturb(false);
                assert!(w.celebration_cue_snapshot(&state).is_none());
            }
            GateCase::DragHeld | GateCase::Departing => {
                assert!(state.snapshot().is_none());
            }
        }
    }
}
