//! World 层动作风味台词（`Flavor`）的高落差落地提示与 `Perform` 同拍衔接测试。

use super::*;

#[test]
fn inv_a7_drop_landing_cue_requires_struggle_or_height_180() {
    use crate::{behavior::LandingEvent, mind::FlavorReason, terrain::SurfaceId};

    let mut w = world();
    let low = w.on_landing(LandingEvent {
        impact: 0.2,
        drop_height_logical: 180.0,
        from_struggle: false,
        surface: SurfaceId::WorkFloor(0),
    });
    assert!(low.is_none());

    let struggled = w
        .on_landing(LandingEvent {
            impact: 0.1,
            drop_height_logical: 20.0,
            from_struggle: true,
            surface: SurfaceId::WorkFloor(0),
        })
        .expect("挣扎落地应给提示");
    assert_eq!(struggled.reason, FlavorReason::Dropped);
    assert_eq!(struggled.cooldown_ms, 120_000);

    let high = w
        .on_landing(LandingEvent {
            impact: 0.5,
            drop_height_logical: 180.1,
            from_struggle: false,
            surface: SurfaceId::WorkFloor(0),
        })
        .expect("高处落地应给提示");
    assert_eq!(high.reason, FlavorReason::Dropped);
}

#[test]
fn perform_flavor_is_carried_and_cleared_when_mind_speaks() {
    use crate::{
        mind::{FlavorReason, Reason},
        perceive::Lifecycle,
    };

    // 1. 同一 mono 下 Observe 先步进后 Perform(Yawn)，挂起的 Flavor 在下一拍 step_actions 保留并可发出。
    let mut emitted = false;
    for seed in 1..200u64 {
        let mut w = World::new(
            Point::new(400, 752),
            Point::new(192, 288),
            Rect::new(0, 0, 1920, 1040),
            seed,
        );
        w.handle(Event::Observe {
            now: UnixMs(1_700_000_001_000),
            mono: MonoMs(1_000),
            idle_ms: 0,
            offset_secs: 0,
        });
        w.handle(Event::Perform {
            behavior: Behavior::Yawn,
            now: MonoMs(1_000),
        });
        // 同 mono 的 Tick 不推进水位，pending_flavor 不丢失。
        w.handle(Event::Tick { now: MonoMs(1_000) });
        let fx = w.handle(Event::Tick { now: MonoMs(1_100) });
        if fx.iter().any(|e| {
            matches!(
                e,
                Effect::Speak {
                    reason: Reason::Flavor(FlavorReason::Yawn),
                    ..
                }
            )
        }) {
            emitted = true;
            break;
        }
    }
    assert!(
        emitted,
        "Perform(Yawn) 挂起的 Flavor 应在下一拍保留并有机会发出"
    );

    // 2. Observe 中 mind.observe 命中时，pending_flavor 应被清空，不泄漏到下一拍 Tick。
    let mut w = world();
    let base_unix = 1_700_000_000_000u64;
    w.handle(Event::Lifecycle {
        what: Lifecycle::Lock,
        now: UnixMs(base_unix - 90 * 60_000),
    });
    w.handle(Event::Lifecycle {
        what: Lifecycle::Unlock,
        now: UnixMs(base_unix + 1_000),
    });
    w.handle(Event::Perform {
        behavior: Behavior::Yawn,
        now: MonoMs(1_000),
    });
    let fx = w.handle(Event::Observe {
        now: UnixMs(base_unix + 1_000),
        mono: MonoMs(1_000),
        idle_ms: 0,
        offset_secs: 0,
    });
    assert!(fx.iter().any(|e| matches!(
        e,
        Effect::Speak {
            reason: Reason::Returned { .. },
            ..
        }
    )));
    assert!(w.behavior.take_flavor_cue().is_none());
}
