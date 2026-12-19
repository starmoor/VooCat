//! 同拍心思台词压制 `Flavor` 且不消耗冷却的回归测试。

use super::*;

#[test]
fn inv_a7_observe_mind_speech_suppresses_flavor_without_burning_cooldown() {
    use crate::{
        behavior::SpeechCue,
        mind::{FlavorReason, Reason},
        perceive::Lifecycle,
    };

    let work = Rect::new(0, 0, 1920, 1040);
    let floor = 1040 - 288;
    let base_unix = 1_700_000_000_000u64;
    // 找一个落地会触发 Dropped 台词的 seed，并在同拍注入解锁问候对照。
    let run = |seed: u64, unlock_greeting: bool| {
        let mut w = World::new(
            Point::new(400, floor - 240),
            Point::new(192, 288),
            work,
            seed,
        );
        w.handle(Event::Tick { now: MonoMs(100) });
        w.handle(Event::DragStart {
            pos: Point::new(480, floor - 140),
        });
        w.handle(Event::DragEnd);
        assert_eq!(w.behavior(), Behavior::Drop);
        // 推进到最后一步落地前。
        let mut t = 100u64;
        let mut land_t = None;
        for _ in 0..80 {
            let mut probe = w.clone();
            let nt = t + 50;
            probe.handle(Event::Tick { now: MonoMs(nt) });
            if probe.pos.y >= floor {
                land_t = Some(nt);
                break;
            }
            w.handle(Event::Tick { now: MonoMs(nt) });
            t = nt;
        }
        let nt = land_t.expect("应能落回地面");
        let unix_now = UnixMs(base_unix + nt);
        if unlock_greeting {
            w.handle(Event::Lifecycle {
                what: Lifecycle::Lock,
                now: UnixMs(unix_now.0 - 90 * 60_000),
            });
            w.handle(Event::Lifecycle {
                what: Lifecycle::Unlock,
                now: unix_now,
            });
        }
        let fx = w.handle(Event::Observe {
            now: unix_now,
            mono: MonoMs(nt),
            idle_ms: 0,
            offset_secs: 0,
        });
        (w, MonoMs(nt), fx)
    };

    let mut verified = false;
    for seed in 1..200u64 {
        let (_, _, fx_plain) = run(seed, false);
        let emitted_drop = fx_plain.iter().any(|e| {
            matches!(
                e,
                Effect::Speak {
                    reason: Reason::Flavor(FlavorReason::Dropped),
                    ..
                }
            )
        });
        if !emitted_drop {
            continue;
        }
        let (mut w_greet, mono, fx_greet) = run(seed, true);
        assert!(
            fx_greet.iter().any(|e| matches!(
                e,
                Effect::Speak {
                    reason: Reason::Returned { .. },
                    ..
                }
            )),
            "seed {seed}: {fx_greet:?}"
        );
        assert!(
            !fx_greet.iter().any(|e| matches!(
                e,
                Effect::Speak {
                    reason: Reason::Flavor(_),
                    ..
                }
            )),
            "同拍有心思台词时应压掉 Flavor"
        );
        // 清掉气泡后同拍用 100% 概率再试，证明冷却未被消耗。
        w_greet.behavior.bubble = None;
        let retry = w_greet.try_emit_flavor(
            SpeechCue {
                reason: FlavorReason::Dropped,
                chance: 1.0,
                cooldown_ms: 120_000,
            },
            mono,
        );
        assert!(retry.is_some(), "被同拍压掉的 Flavor 不应烧掉冷却");
        verified = true;
        break;
    }
    assert!(verified, "200 个 seed 内应至少命中一次高处落地 Dropped");
}
