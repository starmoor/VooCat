//! Batch 81 四情绪伴随微光信号内核单测：验证 `MoodSparkCueState` 四情绪独立触发、淡入/稳态/淡出包络、极端 `dt` 有限性、防重复覆盖及全门控无残留回收。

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
fn mood_spark_all_four_kinds_envelope_and_auto_finish() {
    for kind in MoodSparkCueKind::ALL {
        let mut state = MoodSparkCueState::new();
        assert!(state.snapshot().is_none());
        assert!(state.trigger(kind));

        // 0ms：起始淡入。
        let s0 = state.snapshot().expect("触发后 0ms 应有快照");
        assert_eq!(s0.kind, kind);
        assert_eq!(s0.phase, 0.0);
        assert_eq!(s0.intensity, 0.0);

        // 90ms：淡入中段。
        state.tick(90);
        let fade_in = state.snapshot().expect("淡入段应可见");
        assert_eq!(fade_in.kind, kind);
        assert!(fade_in.intensity > 0.0 && fade_in.intensity < 1.0);
        assert_unit_finite(fade_in.phase, "fade_in.phase");
        assert_unit_finite(fade_in.intensity, "fade_in.intensity");

        // 400ms：稳态 1.0。
        state.tick(310);
        let steady = state.snapshot().expect("稳态段应保持 1.0");
        assert_eq!(steady.kind, kind);
        assert!((steady.intensity - 1.0).abs() < 1e-4);

        // 1190ms：进入最后 420ms 淡出段。
        state.tick(790);
        let fade_out = state.snapshot().expect("淡出段应仍可见");
        assert_eq!(fade_out.kind, kind);
        assert!(fade_out.intensity > 0.0 && fade_out.intensity < 1.0);

        // 1400ms：到期自动归零回落 None。
        state.tick(210);
        assert!(state.snapshot().is_none());
    }
}

#[test]
fn mood_spark_extreme_dt_stays_finite_and_bounded() {
    let dts = [0u64, 1, 60_000, u64::MAX];
    for dt in dts {
        let mut state = MoodSparkCueState::new();
        assert!(state.trigger(MoodSparkCueKind::Playful));
        state.tick(dt);
        if let Some(s) = state.snapshot() {
            assert_unit_finite(s.phase, "phase");
            assert_unit_finite(s.intensity, "intensity");
        }
    }

    let mut state = MoodSparkCueState::new();
    assert!(state.trigger(MoodSparkCueKind::Whimper));
    state.tick(0);
    state.tick(1);
    state.tick(u64::MAX);
    assert!(state.snapshot().is_none());
}

#[test]
fn mood_spark_duplicate_trigger_preserves_kind_and_progress() {
    let mut state = MoodSparkCueState::new();
    assert!(state.trigger(MoodSparkCueKind::Greeting));
    state.tick(400);
    let before = state.snapshot().expect("激活中应有快照");

    // 激活中重复触发不同情绪必须被忽略，保留原 kind 与进度。
    assert!(!state.trigger(MoodSparkCueKind::Affection));
    let after = state.snapshot().expect("重复触发后应保持原播放态");
    assert_eq!(after.kind, before.kind);
    assert_eq!(after.phase, before.phase);
    assert_eq!(after.intensity, before.intensity);

    // 取消或到期后允许再次触发新情绪。
    state.cancel();
    assert!(state.snapshot().is_none());
    assert!(state.trigger(MoodSparkCueKind::Affection));
    assert_eq!(
        state.snapshot().map(|s| s.kind),
        Some(MoodSparkCueKind::Affection)
    );
}

#[test]
fn mood_spark_gates_suppress_immediately_without_resurrection() {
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
        let mut w = fresh_world(8100 + idx as u64);
        let mut state = MoodSparkCueState::new();
        assert!(w.trigger_mood_spark_cue(&mut state, MoodSparkCueKind::Affection));
        w.tick_mood_spark_cue(&mut state, 300);
        assert!(w.mood_spark_cue_snapshot(&state).is_some());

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
                    reason: "batch81_gate".into(),
                    now: MonoMs(1_000),
                });
                assert!(w.is_departing());
            }
        }

        // 无需等待下一拍，对外快照必须即时返回 None。
        assert!(w.mood_spark_cue_snapshot(&state).is_none());
        // 门控期间新触发必须拒绝。
        assert!(!w.trigger_mood_spark_cue(&mut state, MoodSparkCueKind::Playful));

        // 推进一拍后内部状态被清空，恢复门控后不复活旧微光。
        w.tick_mood_spark_cue(&mut state, 100);
        match gate {
            GateCase::PasswordFocus => {
                let _ = w.handle(Event::PasswordFocus {
                    focused: false,
                    now: MonoMs(1_200),
                });
                assert!(w.mood_spark_cue_snapshot(&state).is_none());
            }
            GateCase::DoNotDisturb => {
                w.set_do_not_disturb(false);
                assert!(w.mood_spark_cue_snapshot(&state).is_none());
            }
            GateCase::DragHeld | GateCase::Departing => {
                assert!(state.snapshot().is_none());
            }
        }
    }
}
