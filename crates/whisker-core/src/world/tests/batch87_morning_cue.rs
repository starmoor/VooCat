//! Batch 87 晨间问候微光信号内核单测：验证 `MorningCueState` 独立触发、淡入/稳态/淡出包络、极端 `dt` 有限性、防重复覆盖及全门控无残留回收。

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
fn morning_cue_both_kinds_envelope_and_auto_finish() {
    for kind in MorningCueKind::ALL {
        let mut state = MorningCueState::new();
        assert!(state.snapshot().is_none());
        assert!(state.trigger(kind));

        // 0ms：起始淡入。
        let s0 = state.snapshot().expect("触发后 0ms 应有快照");
        assert_eq!(s0.kind, kind);
        assert_eq!(s0.phase, 0.0);
        assert_eq!(s0.intensity, 0.0);

        // 150ms：淡入中段。
        state.tick(150);
        let fade_in = state.snapshot().expect("淡入段应可见");
        assert_eq!(fade_in.kind, kind);
        assert!(fade_in.intensity > 0.0 && fade_in.intensity < 1.0);
        assert_unit_finite(fade_in.phase, "fade_in.phase");
        assert_unit_finite(fade_in.intensity, "fade_in.intensity");

        // 1_200ms：稳态 1.0。
        state.tick(1_050);
        let steady = state.snapshot().expect("稳态段应保持 1.0");
        assert_eq!(steady.kind, kind);
        assert!((steady.intensity - 1.0).abs() < 1e-4);

        // 2_700ms：淡出中段（最后 600ms）。
        state.tick(1_500);
        let fade_out = state.snapshot().expect("淡出段应仍可见");
        assert_eq!(fade_out.kind, kind);
        assert!(fade_out.intensity > 0.0 && fade_out.intensity < 1.0);

        // 3_000ms：到期自动归零回落 None。
        state.tick(300);
        assert!(state.snapshot().is_none());
    }
}

#[test]
fn morning_cue_extreme_dt_stays_finite_and_bounded() {
    let dts = [0u64, 1, 60_000, u64::MAX];
    for dt in dts {
        let mut state = MorningCueState::new();
        assert!(state.trigger(MorningCueKind::MorningSun));
        state.tick(dt);
        if let Some(s) = state.snapshot() {
            assert_unit_finite(s.phase, "phase");
            assert_unit_finite(s.intensity, "intensity");
        }
    }

    let mut state = MorningCueState::new();
    assert!(state.trigger(MorningCueKind::DewDrop));
    state.tick(0);
    state.tick(1);
    state.tick(u64::MAX);
    assert!(state.snapshot().is_none());
}

#[test]
fn morning_cue_duplicate_trigger_preserves_kind_and_progress() {
    let mut state = MorningCueState::new();
    assert!(state.trigger(MorningCueKind::MorningSun));
    state.tick(700);
    let before = state.snapshot().expect("激活中应有快照");

    // 激活中重复触发不同种类必须被忽略，保留原 kind 与进度。
    assert!(!state.trigger(MorningCueKind::DewDrop));
    let after = state.snapshot().expect("重复触发后应保持原播放态");
    assert_eq!(after.kind, before.kind);
    assert_eq!(after.phase, before.phase);
    assert_eq!(after.intensity, before.intensity);

    // 取消或到期后允许再次触发新种类。
    state.cancel();
    assert!(state.snapshot().is_none());
    assert!(state.trigger(MorningCueKind::DewDrop));
    assert_eq!(
        state.snapshot().map(|s| s.kind),
        Some(MorningCueKind::DewDrop)
    );
}

#[test]
fn morning_cue_gates_suppress_immediately_without_resurrection() {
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
        let mut w = fresh_world(8700 + idx as u64);
        let mut state = MorningCueState::new();
        assert!(w.trigger_morning_cue(&mut state, MorningCueKind::MorningSun));
        w.tick_morning_cue(&mut state, 500);
        assert!(w.morning_cue_snapshot(&state).is_some());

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
                    reason: "batch87_gate".into(),
                    now: MonoMs(1_000),
                });
                assert!(w.is_departing());
            }
        }

        // 无需等待下一拍，对外快照必须即时返回 None。
        assert!(w.morning_cue_snapshot(&state).is_none());
        // 门控期间新触发必须拒绝。
        assert!(!w.trigger_morning_cue(&mut state, MorningCueKind::DewDrop));

        // 推进一拍后内部状态被清空，恢复门控后不复活旧微光。
        w.tick_morning_cue(&mut state, 100);
        match gate {
            GateCase::PasswordFocus => {
                let _ = w.handle(Event::PasswordFocus {
                    focused: false,
                    now: MonoMs(1_200),
                });
                assert!(w.morning_cue_snapshot(&state).is_none());
            }
            GateCase::DoNotDisturb => {
                w.set_do_not_disturb(false);
                assert!(w.morning_cue_snapshot(&state).is_none());
            }
            GateCase::DragHeld | GateCase::Departing => {
                assert!(state.snapshot().is_none());
            }
        }
    }
}
