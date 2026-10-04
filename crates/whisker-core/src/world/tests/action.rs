//! World 层动作系统不变量测试（单一步进、单调时钟、拖拽隐私与风味台词）。

use super::*;

#[cfg(test)]
mod r9b_runner_tests {
    use super::*;
    use crate::stats::{Delta, Stat};

    #[test]
    fn inv_a2_observe_then_tick_at_same_mono_does_not_double_step() {
        let work = Rect::new(0, 0, 1920, 1040);
        let setup = || {
            let mut w = World::new(Point::new(200, 752), Point::new(192, 288), work, 7);
            w.behavior.nest = Point::new(1600, 752);
            w.stats.apply_deltas(&[Delta {
                stat: Stat::Fatigue,
                amount: 85.0,
            }]);
            w
        };
        let mut observe_only = setup();
        let mut observe_and_tick = setup();
        for i in 1..=25u64 {
            let mono = MonoMs(i * 100);
            let obs = Event::Observe {
                now: UnixMs(1_700_000_000_000 + i * 100),
                mono,
                idle_ms: 0,
                offset_secs: 0,
            };
            observe_only.handle(obs.clone());
            observe_and_tick.handle(obs);
            observe_and_tick.handle(Event::Tick { now: mono });
            assert_eq!(observe_only.pos, observe_and_tick.pos, "step {i}");
            assert_eq!(
                observe_only.behavior(),
                observe_and_tick.behavior(),
                "step {i}"
            );
        }
        assert!(observe_only.pos.x > 200, "应真实产生位移");
    }

    #[test]
    fn inv_a3_backwards_mono_does_not_overwrite_watermarks_or_step() {
        let work = Rect::new(0, 0, 1920, 1040);
        let mut w = World::new(Point::new(200, 752), Point::new(192, 288), work, 11);
        w.behavior.nest = Point::new(1600, 752);
        w.stats.apply_deltas(&[Delta {
            stat: Stat::Fatigue,
            amount: 85.0,
        }]);
        w.handle(Event::Tick { now: MonoMs(1000) });
        w.handle(Event::Tick { now: MonoMs(1200) });
        let pos_at_1200 = w.pos;
        // 倒退到 900：位移不变，水位仍停在 1200。
        w.handle(Event::Tick { now: MonoMs(900) });
        assert_eq!(w.pos, pos_at_1200);
        assert_eq!(w.last_tick_at, Some(MonoMs(1200)));
        assert_eq!(w.last_mono, Some(MonoMs(1200)));
        // 再到 1100（仍小于 1200）：依旧跳过且不回写。
        w.handle(Event::Observe {
            now: UnixMs(1100),
            mono: MonoMs(1100),
            idle_ms: 0,
            offset_secs: 0,
        });
        assert_eq!(w.pos, pos_at_1200);
        assert_eq!(w.last_mono, Some(MonoMs(1200)));
    }
}
