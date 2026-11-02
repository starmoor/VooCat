//! World 层动作系统不变量测试（单一步进、单调时钟与拖拽隐私）。

use super::*;

#[cfg(test)]
mod r9b_runner_tests {
    use super::*;
    use crate::stats::{Delta, Stat};

    fn world() -> World {
        World::new(
            Point::new(100, 100),
            Point::new(192, 192),
            Rect::new(0, 0, 1920, 1040),
            1,
        )
    }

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

    #[test]
    fn inv_a6_drag_while_covering_hides_cover_and_recovers_on_landing() {
        let work = Rect::new(0, 0, 1920, 1040);
        let floor = 1040 - 288;
        let mut w = World::new(Point::new(400, floor), Point::new(192, 288), work, 19);
        w.handle(Event::Tick { now: MonoMs(100) });
        w.handle(Event::PasswordFocus {
            focused: true,
            now: MonoMs(200),
        });
        assert_eq!(w.cover_phase(), CoverPhase::Covering);

        // 捂眼期间允许拖走，进入 Held 后暂停显示捂眼覆盖。
        let fx = w.handle(Event::DragStart {
            pos: Point::new(480, floor + 100),
        });
        assert!(
            fx.iter()
                .any(|e| matches!(e, Effect::CaptureMouse { on: true }))
        );
        assert_eq!(w.behavior(), Behavior::Held);
        w.handle(Event::DragDelta { dx: 120, dy: -260 });
        w.handle(Event::Tick { now: MonoMs(300) });
        assert_eq!(w.pose(MonoMs(300)).cover_eyes, 0.0, "被拎起时不叠加捂眼");

        // 松手后在捂眼期间仍继续下落至地面，落地回 Idle 后立刻恢复捂眼。
        let fx = w.handle(Event::DragEnd);
        assert!(
            fx.iter()
                .any(|e| matches!(e, Effect::CaptureMouse { on: false }))
        );
        assert_eq!(w.behavior(), Behavior::Drop);
        let mut t = 300;
        for _ in 0..80 {
            t += 50;
            w.handle(Event::Tick { now: MonoMs(t) });
            if w.behavior() == Behavior::Drop {
                assert_eq!(w.pose(MonoMs(t)).cover_eyes, 0.0);
            } else {
                break;
            }
        }
        assert_eq!(w.pos.y, floor, "应落回当前屏地面线");
        assert_eq!(w.behavior(), Behavior::Idle);
        assert_eq!(w.cover_phase(), CoverPhase::Covering);
    }

    #[test]
    fn inv_a6_password_focus_during_held_and_drop_does_not_interrupt_or_stall() {
        let work = Rect::new(0, 0, 1920, 1040);
        let floor = 1040 - 288;
        let mut w = World::new(Point::new(400, floor - 300), Point::new(192, 288), work, 23);
        w.handle(Event::Tick { now: MonoMs(100) });
        w.handle(Event::DragStart {
            pos: Point::new(480, floor - 200),
        });
        assert_eq!(w.behavior(), Behavior::Held);

        // 拖拽中聚焦密码框：既不松手也不触发捂眼。
        w.handle(Event::PasswordFocus {
            focused: true,
            now: MonoMs(200),
        });
        assert_eq!(w.behavior(), Behavior::Held);
        assert_eq!(w.cover_phase(), CoverPhase::Off);

        // 松手下落中再重复聚焦也不应卡住下落。
        w.handle(Event::DragEnd);
        assert_eq!(w.behavior(), Behavior::Drop);
        w.handle(Event::PasswordFocus {
            focused: true,
            now: MonoMs(250),
        });
        assert_eq!(w.behavior(), Behavior::Drop);
        assert_eq!(w.cover_phase(), CoverPhase::Off);

        let mut t = 250;
        for _ in 0..80 {
            t += 50;
            w.handle(Event::Tick { now: MonoMs(t) });
            if w.behavior() == Behavior::Idle {
                break;
            }
        }
        assert_eq!(w.pos.y, floor);
        assert_eq!(w.behavior(), Behavior::Idle);
        assert_eq!(
            w.cover_phase(),
            CoverPhase::Covering,
            "落地回 Idle 后应立刻补上捂眼"
        );
    }

    #[test]
    fn inv_a6_password_focus_ignored_during_peeking_and_lowering_while_held() {
        let work = Rect::new(0, 0, 1920, 1040);
        let floor = 1040 - 288;
        let mut w = World::new(Point::new(400, floor), Point::new(192, 288), work, 29);
        w.handle(Event::PasswordFocus {
            focused: true,
            now: MonoMs(100),
        });
        assert_eq!(w.cover_phase(), CoverPhase::Covering);
        // 失焦进入 Peeking。
        w.handle(Event::PasswordFocus {
            focused: false,
            now: MonoMs(200),
        });
        assert_eq!(w.cover_phase(), CoverPhase::Peeking);
        // 拎起后立刻再聚焦密码框，Held 应抑制回到 Covering。
        w.handle(Event::DragStart {
            pos: Point::new(480, floor + 80),
        });
        w.handle(Event::PasswordFocus {
            focused: true,
            now: MonoMs(250),
        });
        assert_eq!(w.behavior(), Behavior::Held);
        assert_eq!(w.cover_phase(), CoverPhase::Peeking);
        // 等 Peeking 过渡到 Lowering，再次聚焦仍应被抑制。
        let mut t = 250;
        for _ in 0..40 {
            t += 100;
            w.handle(Event::Tick { now: MonoMs(t) });
            if w.cover_phase() == CoverPhase::Lowering {
                break;
            }
        }
        if w.cover_phase() == CoverPhase::Lowering {
            w.handle(Event::PasswordFocus {
                focused: true,
                now: MonoMs(t + 10),
            });
            assert_eq!(w.cover_phase(), CoverPhase::Lowering);
        }
    }

    #[test]
    fn drag_delta_does_not_overflow() {
        let mut w = world();
        w.handle(Event::DragStart {
            pos: Point::new(200, 160),
        });
        w.handle(Event::DragDelta {
            dx: i32::MAX,
            dy: i32::MIN,
        });
        assert_eq!(w.pos, Point::new(1920 - 192, 0));
    }

    #[test]
    fn a_dragged_cat_does_not_walk_out_of_your_hand() {
        let mut w = world();
        w.behavior.nest = Point::new(1500, 0);
        w.stats.apply_deltas(&[Delta {
            stat: Stat::Fatigue,
            amount: 80.0,
        }]);
        // 跳过睡前打哈欠，进入回窝走动。
        let mut mono = 0;
        for _ in 0..20 {
            w.handle(Event::Observe {
                now: UnixMs(mono),
                mono: MonoMs(mono),
                idle_ms: 0,
                offset_secs: 8 * 3600,
            });
            if w.behavior() == Behavior::Walk {
                break;
            }
            mono += 100;
        }
        assert_eq!(w.behavior(), Behavior::Walk);
        w.handle(Event::DragStart {
            pos: Point::new(200, 160),
        });
        w.handle(Event::DragDelta { dx: -50, dy: 200 });
        let held = w.pos;
        mono += 100;
        let fx = w.handle(Event::Observe {
            now: UnixMs(mono),
            mono: MonoMs(mono),
            idle_ms: 0,
            offset_secs: 8 * 3600,
        });
        assert_eq!(w.pos, held, "被拖着时行为层不该挪窗口");
        assert!(!fx.iter().any(|e| matches!(e, Effect::MoveWindow { .. })));
        // 松手后从新的位置下落回地面。
        w.handle(Event::DragEnd);
        mono += 100;
        let fx = w.handle(Event::Observe {
            now: UnixMs(mono),
            mono: MonoMs(mono),
            idle_ms: 0,
            offset_secs: 8 * 3600,
        });
        assert!(
            fx.iter().any(|e| matches!(e, Effect::MoveWindow { .. })),
            "{fx:?}"
        );
    }

    #[test]
    fn onboard_start_while_held_releases_mouse_capture() {
        use crate::onboard::OnboardAct;

        let mut w = world();
        w.handle(Event::DragStart {
            pos: Point::new(150, 150),
        });
        assert_eq!(w.behavior(), Behavior::Held);
        let fx = w.handle(Event::OnboardStart {
            act: OnboardAct::Package,
            replay: true,
            name: "团子".into(),
            now: MonoMs(500),
        });
        assert!(
            fx.iter()
                .any(|e| matches!(e, Effect::CaptureMouse { on: false })),
            "{fx:?}"
        );
        assert!(w.is_onboarding());
        assert_eq!(w.behavior(), Behavior::Idle);
    }

    #[test]
    fn same_or_backward_tick_preserves_win_vel_and_rig() {
        let mut w = world();
        w.handle(Event::DragStart {
            pos: Point::new(150, 150),
        });
        w.handle(Event::Tick { now: MonoMs(100) });
        w.handle(Event::DragDelta { dx: 80, dy: 40 });
        w.handle(Event::Tick { now: MonoMs(150) });
        let vel_before = w.win_vel;
        let rig_before = w.rig_pose(MonoMs(150));
        assert!(vel_before[0].abs() > 1.0 || vel_before[1].abs() > 1.0);

        w.handle(Event::Tick { now: MonoMs(150) });
        assert_eq!(w.win_vel, vel_before);
        assert_eq!(w.rig_pose(MonoMs(150)), rig_before);

        w.handle(Event::Tick { now: MonoMs(120) });
        assert_eq!(w.win_vel, vel_before);
        assert_eq!(w.rig_pose(MonoMs(150)), rig_before);
    }

    #[test]
    fn password_focus_while_held_suppresses_flavor_and_perform() {
        use crate::{
            behavior::{ActionPayload, SpeechCue},
            mind::FlavorReason,
            time::UnixMs,
        };

        let mut w = world();
        w.handle(Event::Tick { now: MonoMs(100) });
        w.handle(Event::DragStart {
            pos: Point::new(150, 150),
        });
        w.handle(Event::PasswordFocus {
            focused: true,
            now: MonoMs(200),
        });
        assert_eq!(w.behavior(), Behavior::Held);
        assert_eq!(w.cover_phase(), CoverPhase::Off);
        // Perform 与 Observe 均应被抑制，且 Held 期间不推进微动作/不置 struggled。
        w.handle(Event::Perform {
            behavior: Behavior::Groom,
            now: MonoMs(250),
        });
        let obs = w.handle(Event::Observe {
            now: UnixMs(1_700_000_000_000),
            mono: MonoMs(260),
            idle_ms: 0,
            offset_secs: 0,
        });
        assert!(!obs.iter().any(|e| matches!(e, Effect::Speak { .. })));
        let cue = SpeechCue {
            reason: FlavorReason::HeldStruggle,
            chance: 1.0,
            cooldown_ms: 90_000,
        };
        assert!(w.try_emit_flavor(cue, MonoMs(300)).is_none());
        for step in 1..=25 {
            let fx = w.handle(Event::Tick {
                now: MonoMs(300 + step * 200),
            });
            assert!(!fx.iter().any(|e| matches!(e, Effect::Speak { .. })));
            assert!(!w.behavior.is_grooming());
            assert!(matches!(
                w.behavior.runner.active.payload,
                ActionPayload::Held { struggled: false }
            ));
        }
        assert!(w.behavior.runner.pending.is_none());
        assert_eq!(w.behavior(), Behavior::Held);
    }

    #[test]
    fn sleep_waking_under_password_focus_covers_same_tick_and_flavor_clears_on_switch() {
        let mut w = world();
        w.handle(Event::Tick { now: MonoMs(100) });
        w.handle(Event::Perform {
            behavior: Behavior::Groom,
            now: MonoMs(100),
        });
        assert_eq!(w.behavior(), Behavior::Groom);
        // 过 min_commit_ms (800ms) 后切到无风味的 Stretch，Groom 挂起的 Flavor 必须失效。
        w.handle(Event::Perform {
            behavior: Behavior::Stretch,
            now: MonoMs(1000),
        });
        assert_eq!(w.behavior(), Behavior::Stretch);
        assert!(w.behavior.take_flavor_cue().is_none());

        // Sleep 自然醒来时若仍在密码框聚焦，应在同一拍立即补捂眼。
        w.behavior.current = Behavior::Sleep;
        w.behavior.runner.active.behavior = Behavior::Sleep;
        w.behavior.runner.active.started = Some(MonoMs(1000));
        w.behavior.runner.active.deadline = Some(MonoMs(1200));
        w.handle(Event::PasswordFocus {
            focused: true,
            now: MonoMs(1100),
        });
        assert_eq!(w.cover_phase(), CoverPhase::Off);
        w.handle(Event::Tick {
            now: MonoMs(1_000_000),
        });
        assert_ne!(w.behavior(), Behavior::Sleep);
        assert_eq!(w.cover_phase(), CoverPhase::Covering);
    }

    #[test]
    fn depart_clears_support_and_blocks_observe_jump_walk_debug() {
        use crate::{
            behavior::{Behavior, JumpRejectReason},
            terrain::{BlockingWindow, SurfaceId, enclosing_blocking_window},
            time::UnixMs,
        };
        let mut w = world();
        let surf = SurfaceId::WindowTop { id: 9, pid: 1 };
        w.support = Some(surf);
        w.handle(Event::Menu {
            item: MENU_QUIT,
            now: MonoMs(100),
        });
        assert!(w.is_departing());
        assert_eq!(w.support, None);
        let age_before = w.age_months();
        let fx = w.handle(Event::Observe {
            now: UnixMs(10_000),
            mono: MonoMs(5_000),
            idle_ms: 0,
            offset_secs: 0,
        });
        assert!(fx.is_empty());
        assert_eq!(w.age_months(), age_before);
        w.handle(Event::Windows(vec![super::super::terrain_jump::make_win(
            9,
            1,
            Rect::new(200, 600, 300, 200),
        )]));
        assert!(
            w.handle(Event::WindowTracked {
                id: 9,
                state: None,
                now: MonoMs(5_050),
            })
            .is_empty()
        );
        assert_eq!(w.support, None);
        assert_eq!(
            w.request_jump_direction(true, MonoMs(5_100)),
            Err(JumpRejectReason::Departing)
        );
        assert!(w.request_walk(1, MonoMs(5_200)).is_err());
        assert!(
            w.debug_trigger_behavior(Behavior::Stretch, MonoMs(5_300))
                .is_err()
        );

        // B-P2-4: enclosing_blocking_window 与输入顺序无关，优先选最宽窗。
        let narrow = BlockingWindow {
            id: SurfaceId::WindowTop { id: 1, pid: 1 },
            rect: Rect::new(200, 800, 100, 200),
        };
        let wide = BlockingWindow {
            id: SurfaceId::WindowTop { id: 2, pid: 1 },
            rect: Rect::new(100, 800, 300, 200),
        };
        assert_eq!(
            enclosing_blocking_window(&[narrow, wide], 250, 1.0),
            Some(wide)
        );
        assert_eq!(
            enclosing_blocking_window(&[wide, narrow], 250, 1.0),
            Some(wide)
        );
    }
}
