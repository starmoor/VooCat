//! World 层动作系统不变量测试（单一步进、单调时钟、拖拽隐私与风味台词）。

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
    fn inv_a7_speech_gate_suppresses_busy_sleep_quiet_away_cover_and_onboard() {
        use crate::{
            apps::Category,
            behavior::{FLAVOR_SPEECH_MS, SpeechCue},
            mind::{FlavorReason, Reason},
            onboard::OnboardAct,
            perceive::{Presence, WindowInfo},
        };

        let cue = SpeechCue {
            reason: FlavorReason::Sneeze,
            chance: 1.0,
            cooldown_ms: 120_000,
        };
        let mut w = world();
        // 气泡被占时（含截止时刻）不覆盖。
        w.say("先说完这句", MonoMs(1_000), 3_000);
        assert!(w.try_emit_flavor(cue, MonoMs(1_000)).is_none());
        assert!(w.try_emit_flavor(cue, MonoMs(4_000)).is_none());
        // Away / Locked / NaN / 0 概率均拦截。
        assert!(
            w.behavior
                .try_flavor(cue, MonoMs(5_000), Presence::Away, false)
                .is_none()
        );
        assert!(
            w.behavior
                .try_flavor(cue, MonoMs(5_000), Presence::Locked, false)
                .is_none()
        );
        for bad in [0.0, f32::NAN, -0.5] {
            let bad_cue = SpeechCue { chance: bad, ..cue };
            assert!(w.try_emit_flavor(bad_cue, MonoMs(5_000)).is_none());
        }
        // 全屏 Quiet 拦截，移除后恢复。
        w.perception.windows.push(WindowInfo {
            id: 1,
            rect: Rect::new(0, 0, 1920, 1080),
            title: "game".into(),
            app: "game.exe".into(),
            category: Category::Other,
            minimized: false,
            fullscreen: true,
        });
        assert!(w.try_emit_flavor(cue, MonoMs(5_000)).is_none());
        w.perception.windows.clear();

        // 密码框捂眼期间拦截。
        w.handle(Event::PasswordFocus {
            focused: true,
            now: MonoMs(5_000),
        });
        assert_eq!(w.cover_phase(), CoverPhase::Covering);
        assert!(w.try_emit_flavor(cue, MonoMs(5_000)).is_none());

        // 睡眠中拦截且不唤醒。
        let mut ws = world();
        ws.behavior.current = Behavior::Sleep;
        assert!(ws.try_emit_flavor(cue, MonoMs(5_000)).is_none());
        assert_eq!(ws.behavior(), Behavior::Sleep);

        // 开箱流程中拦截。
        let mut wo = world();
        wo.handle(Event::OnboardStart {
            act: OnboardAct::Package,
            replay: false,
            name: "橘子".into(),
            now: MonoMs(1_000),
        });
        assert!(wo.is_onboarding());
        assert!(wo.try_emit_flavor(cue, MonoMs(2_000)).is_none());

        // 气泡过期后正常放出，带空文案与标准时长。
        let mut ok_w = world();
        ok_w.say("短句", MonoMs(1_000), 3_000);
        let eff = ok_w.try_emit_flavor(cue, MonoMs(4_001));
        assert!(matches!(
            eff,
            Some(Effect::Speak {
                ref text,
                ms,
                reason: Reason::Flavor(FlavorReason::Sneeze),
            }) if text.is_empty() && ms == FLAVOR_SPEECH_MS
        ));
    }

    #[test]
    fn inv_a7_flavor_per_reason_and_global_cooldowns_use_mono_ms() {
        use crate::{
            behavior::{FLAVOR_GLOBAL_COOLDOWN_MS, SpeechCue},
            mind::FlavorReason,
            perceive::Presence,
        };

        let sneeze = SpeechCue {
            reason: FlavorReason::Sneeze,
            chance: 1.0,
            cooldown_ms: 120_000,
        };
        let yawn = SpeechCue {
            reason: FlavorReason::Yawn,
            chance: 1.0,
            cooldown_ms: 180_000,
        };
        let mut w = world();
        let t0 = 10_000u64;
        assert_eq!(
            w.behavior
                .try_flavor(sneeze, MonoMs(t0), Presence::Active, false),
            Some(FlavorReason::Sneeze)
        );
        // 全局 45s 冷却内其他类别也被拦。
        assert!(
            w.behavior
                .try_flavor(
                    yawn,
                    MonoMs(t0 + FLAVOR_GLOBAL_COOLDOWN_MS - 1),
                    Presence::Active,
                    false,
                )
                .is_none()
        );
        // 满 45s 后同类仍受 120s 冷却限制，异类放行。
        let t_global = t0 + FLAVOR_GLOBAL_COOLDOWN_MS;
        assert!(
            w.behavior
                .try_flavor(sneeze, MonoMs(t_global), Presence::Active, false)
                .is_none()
        );
        assert_eq!(
            w.behavior
                .try_flavor(yawn, MonoMs(t_global), Presence::Idle, false),
            Some(FlavorReason::Yawn)
        );
        // 同类满 120s 前仍拦，满 120s 后放行。
        assert!(
            w.behavior
                .try_flavor(sneeze, MonoMs(t0 + 119_999), Presence::Active, false)
                .is_none()
        );
        assert_eq!(
            w.behavior
                .try_flavor(sneeze, MonoMs(t0 + 120_000), Presence::Active, false),
            Some(FlavorReason::Sneeze)
        );
        // MonoMs::MAX 饱和加法不溢出。
        let mut wmax = world();
        assert_eq!(
            wmax.behavior
                .try_flavor(sneeze, MonoMs(u64::MAX), Presence::Active, false),
            Some(FlavorReason::Sneeze)
        );
    }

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

    #[test]
    fn inv_a7_drop_landing_cue_requires_struggle_or_height_120() {
        use crate::{behavior::LandingEvent, mind::FlavorReason};

        let mut w = world();
        let low = w.on_landing(LandingEvent {
            impact: 0.2,
            drop_height_logical: 80.0,
            from_struggle: false,
        });
        assert!(low.is_none());

        let struggled = w
            .on_landing(LandingEvent {
                impact: 0.1,
                drop_height_logical: 20.0,
                from_struggle: true,
            })
            .expect("挣扎落地应给提示");
        assert_eq!(struggled.reason, FlavorReason::Dropped);
        assert_eq!(struggled.cooldown_ms, 120_000);

        let high = w
            .on_landing(LandingEvent {
                impact: 0.5,
                drop_height_logical: 120.0,
                from_struggle: false,
            })
            .expect("高处落地应给提示");
        assert_eq!(high.reason, FlavorReason::Dropped);
    }
}
