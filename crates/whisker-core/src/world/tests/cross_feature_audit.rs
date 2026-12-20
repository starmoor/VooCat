//! ID-62 跨特性互斥矩阵、隐私/安全门控一致性、里程碑单调性与确定性复合 Fuzz 回归测试。

use crate::{
    apps::Category,
    event::{Event, PeekBoxCommand, PeerCat, PeerSkitKind, TreatKind, WeatherKind, YarnCommand},
    geom::{Point, Rect},
    onboard::OnboardAct,
    perceive::WindowInfo,
    pomodoro::{PomodoroCommand, PomodoroConfig},
    pose::Pose,
    rig::RigPose,
    time::MonoMs,
    world::{MilestoneSnapshot, World},
    xorshift64,
};

fn make_world(seed: u64) -> World {
    let work = Rect::new(0, 0, 1920, 1080);
    let size = Point::new(200, 200);
    let pos = Point::new(800, 1080 - 200);
    let mut w = World::new(pos, size, work, seed);
    w.set_wander(crate::behavior::WanderFrequency::Off);
    w.handle(Event::Tick { now: MonoMs(1_000) });
    w
}

fn fullscreen_window() -> WindowInfo {
    WindowInfo {
        id: 97,
        pid: 970,
        app: "game.exe".into(),
        title: "Full".into(),
        category: Category::Game,
        rect: Rect::new(0, 0, 1920, 1080),
        fullscreen: true,
        minimized: false,
    }
}

fn assert_pose_finite(p: &Pose) {
    let vals = [
        p.body_dx,
        p.body_dy,
        p.body_squash,
        p.body_tilt,
        p.spine_arch,
        p.head_dx,
        p.head_dy,
        p.head_tilt,
        p.ear_l,
        p.ear_r,
        p.eye_open,
        p.pupil_scale,
        p.gaze_x,
        p.gaze_y,
        p.tail_lift,
        p.tail_wag,
        p.cover_eyes,
        p.cover_peek,
        p.ground_alpha,
        p.landing_dust,
        p.mouth_open,
        p.paw_lift[0],
        p.paw_lift[1],
        p.leg_dx[0],
        p.leg_dx[1],
        p.leg_dx[2],
        p.leg_dx[3],
        p.leg_lift[0],
        p.leg_lift[1],
        p.leg_lift[2],
        p.leg_lift[3],
    ];
    assert!(vals.iter().all(|v| v.is_finite()), "Pose 出现非有限浮点值");
}

fn assert_rig_finite(r: &RigPose) {
    assert!(r.pelvis[0].is_finite() && r.pelvis[1].is_finite());
    assert!(r.chest[0].is_finite() && r.chest[1].is_finite());
    assert!(r.neck[0].is_finite() && r.neck[1].is_finite());
    assert!(r.head[0].is_finite() && r.head[1].is_finite());
    assert!(r.head_tilt.is_finite() && r.body_squash.is_finite());
    assert!(r.ear_l.is_finite() && r.ear_r.is_finite());
    assert!(r.eye_open.is_finite() && r.pupil_scale.is_finite());
    assert!(r.gaze_x.is_finite() && r.gaze_y.is_finite() && r.gaze_screen_x.is_finite());
    assert!(r.facing_scale.is_finite() && r.head_yaw.is_finite() && r.tail_yaw.is_finite());
    for pt in r.tail {
        assert!(pt[0].is_finite() && pt[1].is_finite());
    }
    if let Some(sp) = r.stage_prop {
        assert!(
            sp.phase.presence().is_finite(),
            "stage_prop presence 非有限"
        );
        assert!(sp.phase.param().is_finite(), "stage_prop param 非有限");
    }
}

fn assert_milestones_monotonic(prev: MilestoneSnapshot, next: MilestoneSnapshot) {
    assert!(next.laser_catches >= prev.laser_catches);
    assert!(next.peek_box_swats >= prev.peek_box_swats);
    assert!(next.treats_fed >= prev.treats_fed);
    assert!(next.yarn_bats >= prev.yarn_bats);
    assert!(next.purr_sessions >= prev.purr_sessions);
    assert!(next.sunbath_sessions >= prev.sunbath_sessions);
    assert!(next.scratch_sessions >= prev.scratch_sessions);
    assert!(next.pomodoro_completed >= prev.pomodoro_completed);
    assert!(next.drink_checkins >= prev.drink_checkins);
    assert!(next.todo_clears >= prev.todo_clears);
}

fn assert_mutual_exclusion(w: &World) {
    let active_count = u8::from(w.laser_active())
        + u8::from(w.peek_box_active())
        + u8::from(w.treat_active())
        + u8::from(w.yarn_active())
        + u8::from(w.scratch_break_active())
        + u8::from(w.nest_occupied())
        + u8::from(w.peer_skit_active());
    assert!(
        active_count <= 1,
        "互斥玩法同时处于活跃态: laser={} peek={} treat={} yarn={} scratch={} nest={} skit={}",
        w.laser_active(),
        w.peek_box_active(),
        w.treat_active(),
        w.yarn_active(),
        w.scratch_break_active(),
        w.nest_occupied(),
        w.peer_skit_active()
    );
}

fn assert_privacy_getters_silent(w: &World, now: MonoMs, label: &str) {
    let laser = w.laser_visual_state();
    let nest = w.nest_status();
    let checks = [
        ("weather", w.weather_visual_state(now).is_none()),
        ("ambient_mood", w.ambient_mood_state(now).is_none()),
        (
            "sunbath",
            !w.sunbath_active() && w.sunbath_intensity() == 0.0,
        ),
        ("scratch_break", !w.scratch_break_active()),
        ("laser", !laser.active && laser.dot.is_none()),
        ("yarn", w.yarn_visual_state().is_none()),
        ("peek_box", !w.peek_box_status().active),
        ("treat", !w.treat_status().active),
        ("nest", !nest.placed && !nest.occupied),
        ("pawprints", !w.pawprints_visual_state(now).active),
        ("peer_skit", !w.peer_skit_status().active),
        ("water_bowl", !w.water_bowl_snapshot().active),
        ("breathing", !w.breathing_snapshot().active),
        ("plant", !w.plant_snapshot().active),
    ];
    for (name, ok) in checks {
        assert!(ok, "{label}: {name} 应静默");
    }
}

fn nearby_peer() -> PeerCat {
    PeerCat {
        id: "cat-2".into(),
        pos: Point::new(940, 880),
        head: Point::new(1_040, 940),
        facing_left: true,
        sleeping: false,
    }
}

#[test]
fn pairwise_mutual_exclusion_matrix_leaves_no_conflict() {
    let starters: [&dyn Fn(&mut World); 8] = [
        &|w| {
            w.handle(Event::LaserMode(true));
        },
        &|w| {
            w.handle(Event::PeekBox(PeekBoxCommand::Start));
        },
        &|w| {
            w.handle(Event::FeedTreat(TreatKind::Fish));
        },
        &|w| {
            w.handle(Event::YarnBall(YarnCommand::Spawn));
        },
        &|w| {
            w.handle(Event::Sunbath);
        },
        &|w| {
            w.handle(Event::ScratchBreak);
        },
        &|w| {
            w.handle(Event::PlaceNest(Some(800)));
            w.handle(Event::NapInNest);
        },
        &|w| {
            w.handle(Event::Peers(vec![nearby_peer()]));
            w.handle(Event::PeerSkit(PeerSkitKind::SyncSlowBlink));
        },
    ];

    for (i, first) in starters.iter().enumerate() {
        for (j, second) in starters.iter().enumerate() {
            if i == j {
                continue;
            }
            let mut w = make_world(2026_0970 + (i * 10 + j) as u64);
            first(&mut w);
            w.handle(Event::Tick { now: MonoMs(1_100) });
            assert_mutual_exclusion(&w);

            second(&mut w);
            w.handle(Event::Tick { now: MonoMs(1_200) });
            assert_mutual_exclusion(&w);
            assert_pose_finite(&w.pose(MonoMs(1_200)));
            assert_rig_finite(&w.rig_pose(MonoMs(1_200)));
        }
    }
}

#[test]
fn privacy_and_safety_gates_silence_all_visual_getters_consistently() {
    type GateEntry<'a> = (&'a str, &'a dyn Fn(&mut World));
    let gates: [GateEntry<'_>; 6] = [
        ("fullscreen", &|w| {
            w.handle(Event::Windows(vec![fullscreen_window()]));
        }),
        ("password_focus", &|w| {
            w.handle(Event::PasswordFocus {
                focused: true,
                now: MonoMs(2_000),
            });
        }),
        ("onboard", &|w| {
            w.handle(Event::OnboardStart {
                act: OnboardAct::Package,
                replay: true,
                name: "团子".into(),
                now: MonoMs(2_000),
            });
        }),
        ("depart", &|w| {
            w.handle(Event::RequestQuit {
                reason: "audit".into(),
                now: MonoMs(2_000),
            });
        }),
        ("do_not_disturb", &|w| {
            w.set_do_not_disturb(true);
        }),
        ("drag_held", &|w| {
            w.handle(Event::DragStart {
                pos: Point::new(900, 980),
            });
        }),
    ];

    for (label, apply_gate) in gates {
        let mut w = make_world(2026_0971);
        w.handle(Event::Weather(WeatherKind::Rain));
        w.handle(Event::PlaceNest(Some(800)));
        w.handle(Event::Pawprints);
        w.handle(Event::Peers(vec![nearby_peer()]));
        w.handle(Event::PeerSkit(PeerSkitKind::CheekNuzzle));
        w.handle(Event::ToggleBreathingGuide { enable: Some(true) });
        w.handle(Event::WaterPlant);
        w.handle(Event::Tick { now: MonoMs(1_500) });

        apply_gate(&mut w);
        // 先验证在未推进下一 tick 时只读 getter 已立即静默。
        if label != "do_not_disturb" && label != "drag_held" {
            assert_privacy_getters_silent(&w, MonoMs(2_000), label);
        }
        if label == "do_not_disturb" {
            assert!(w.weather_visual_state(MonoMs(2_000)).is_none());
            assert!(w.ambient_mood_state(MonoMs(2_000)).is_none());
            assert!(!w.sunbath_active());
            assert!(!w.laser_visual_state().active);
            assert!(w.yarn_visual_state().is_none());
            assert!(!w.peek_box_status().active);
            assert!(!w.pawprints_visual_state(MonoMs(2_000)).active);
            assert!(!w.peer_skit_status().active);
        }
        if label == "drag_held" {
            assert!(!w.sunbath_active());
            assert!(!w.laser_visual_state().active);
            assert!(w.yarn_visual_state().is_none());
            assert!(!w.peek_box_status().active);
            assert!(!w.treat_status().active);
            assert!(!w.nest_status().occupied);
            assert!(!w.peer_skit_status().active);
        }

        // 推进一拍后再确认状态一致。
        w.handle(Event::Tick { now: MonoMs(2_100) });
        if label != "do_not_disturb" && label != "drag_held" {
            assert_privacy_getters_silent(&w, MonoMs(2_100), label);
        }
        assert_mutual_exclusion(&w);
        assert_pose_finite(&w.pose(MonoMs(2_100)));
        assert_rig_finite(&w.rig_pose(MonoMs(2_100)));
    }
}

#[test]
fn milestone_pomodoro_count_survives_stop_restart_and_backward_time() {
    let mut w = make_world(2026_0972);
    w.handle(Event::Pomodoro(PomodoroCommand::Start(
        PomodoroConfig::new(1, 1),
    )));
    // 推进 61s 完成第 1 轮专注。
    w.handle(Event::Tick {
        now: MonoMs(62_000),
    });
    assert_eq!(w.milestone_snapshot().pomodoro_completed, 1);

    // 停止与重开不应把累计里程碑清零。
    w.handle(Event::Pomodoro(PomodoroCommand::Stop));
    assert_eq!(w.milestone_snapshot().pomodoro_completed, 1);
    w.handle(Event::Pomodoro(PomodoroCommand::Start(
        PomodoroConfig::new(1, 1),
    )));
    assert_eq!(w.milestone_snapshot().pomodoro_completed, 1);

    // 时间倒退不应导致计数回退。
    w.handle(Event::Tick { now: MonoMs(500) });
    assert_eq!(w.milestone_snapshot().pomodoro_completed, 1);
}

#[test]
fn extreme_inputs_and_rapid_toggles_keep_pose_and_rig_finite() {
    let mut w = make_world(2026_0973);
    w.handle(Event::LaserMode(true));
    w.handle(Event::Cursor {
        pos: Point::new(i32::MAX, i32::MIN),
        on_body: true,
    });
    w.handle(Event::Tick { now: MonoMs(1_000) });
    w.handle(Event::Cursor {
        pos: Point::new(i32::MIN, i32::MAX),
        on_body: true,
    });
    w.handle(Event::Tick {
        now: MonoMs(1_000 + 3_600_000),
    });
    w.handle(Event::YarnBall(YarnCommand::Flick { vx: f32::NAN }));
    w.handle(Event::YarnBall(YarnCommand::Flick { vx: f32::INFINITY }));
    w.handle(Event::YarnBall(YarnCommand::Flick {
        vx: f32::NEG_INFINITY,
    }));
    w.handle(Event::Weather(WeatherKind::Snow));
    w.handle(Event::Weather(WeatherKind::Leaves));
    w.handle(Event::Weather(WeatherKind::Rain));
    w.handle(Event::Weather(WeatherKind::Clear));
    w.handle(Event::Tick {
        now: MonoMs(1_000 + 3_600_000),
    });
    assert_pose_finite(&w.pose(MonoMs(1_000 + 3_600_000)));
    assert_rig_finite(&w.rig_pose(MonoMs(1_000 + 3_600_000)));
}

#[test]
fn deterministic_cross_feature_fuzz_invariants() {
    let seeds = [0xA11CE_u64, 0xB0B_u64, 0xC47_u64, 0xD00D_u64];
    for seed in seeds {
        let mut rng = seed;
        let mut w = make_world(seed);
        let mut now = 1_000u64;
        let mut prev_milestones = w.milestone_snapshot();
        let mut prev_ped = w.pedometer_snapshot();
        let mut prev_timer_completed = w.quick_timer_status(MonoMs(now)).completed_count;
        let mut prev_plant_waterings = w.plant_snapshot().waterings;

        for _ in 0..1_200 {
            let r = xorshift64(&mut rng);
            let step_ms = match r % 10 {
                0 => 0,
                1 => 16,
                2 => 50,
                3 => 250,
                4 => 1_500,
                _ => 100,
            };
            if r.is_multiple_of(97) {
                // 偶尔投递倒退单调时间。
                now = now.saturating_sub(500);
            } else {
                now = now.saturating_add(step_ms);
            }
            let ts = MonoMs(now);

            match (r >> 8) % 31 {
                0 => {
                    w.handle(Event::LaserMode((r & 1) == 0));
                }
                1 => {
                    let cmd = match (r >> 16) % 4 {
                        0 => PeekBoxCommand::Start,
                        1 => PeekBoxCommand::Swat,
                        2 => PeekBoxCommand::Pop,
                        _ => PeekBoxCommand::Stop,
                    };
                    w.handle(Event::PeekBox(cmd));
                }
                2 => {
                    let kind = if (r & 1) == 0 {
                        TreatKind::Fish
                    } else {
                        TreatKind::Tube
                    };
                    w.handle(Event::FeedTreat(kind));
                }
                3 => {
                    let cmd = match (r >> 16) % 3 {
                        0 => YarnCommand::Spawn,
                        1 => YarnCommand::Flick {
                            vx: ((r % 1000) as f32) - 500.0,
                        },
                        _ => YarnCommand::Stop,
                    };
                    w.handle(Event::YarnBall(cmd));
                }
                4 => {
                    let wk = match (r >> 16) % 5 {
                        0 => WeatherKind::Clear,
                        1 => WeatherKind::Rain,
                        2 => WeatherKind::Snow,
                        3 => WeatherKind::Leaves,
                        _ => WeatherKind::Sunbeam,
                    };
                    w.handle(Event::Weather(wk));
                }
                5 => drop(w.handle(Event::Sunbath)),
                6 => drop(w.handle(Event::ScratchBreak)),
                7 => drop(w.handle(Event::StopEnvAct)),
                8 => {
                    let x = (r % 2400) as i32 - 200;
                    let y = ((r >> 12) % 1400) as i32 - 100;
                    w.handle(Event::Cursor {
                        pos: Point::new(x, y),
                        on_body: (r & 2) == 0,
                    });
                }
                9 => drop(w.handle(Event::PasswordFocus {
                    focused: (r & 1) == 0,
                    now: ts,
                })),
                10 => drop(w.handle(Event::Windows(if (r & 1) == 0 {
                    vec![fullscreen_window()]
                } else {
                    vec![]
                }))),
                11 => drop(w.set_do_not_disturb((r & 1) == 0)),
                12 => drop(w.handle(Event::Pomodoro(if (r & 1) == 0 {
                    PomodoroCommand::Start(PomodoroConfig::new(1, 1))
                } else {
                    PomodoroCommand::Stop
                }))),
                13 => drop(w.handle(Event::Key)),
                14 => drop(w.handle(Event::DragStart {
                    pos: Point::new(900, 980),
                })),
                15 => drop(w.handle(Event::DragEnd)),
                16 => drop(w.handle(Event::LocalHour {
                    hour: ((r >> 16) % 24) as u8,
                })),
                17 => drop(w.handle(Event::PlaceNest(Some(((r % 1600) as i32) + 80)))),
                18 => drop(w.handle(Event::NapInNest)),
                19 => drop(w.handle(Event::RemoveNest)),
                20 => drop(w.handle(Event::Pawprints)),
                21 => drop(w.handle(Event::Peers(if (r & 1) == 0 {
                    vec![nearby_peer()]
                } else {
                    vec![]
                }))),
                22 => {
                    let kind = match (r >> 16) % 3 {
                        0 => PeerSkitKind::SyncSlowBlink,
                        1 => PeerSkitKind::ShareYarn,
                        _ => PeerSkitKind::CheekNuzzle,
                    };
                    w.handle(Event::PeerSkit(kind));
                }
                23 => drop(w.handle(Event::StartQuickTimer {
                    minutes: ((r >> 16) % 220) as u16,
                    label: if (r & 1) == 0 {
                        String::new()
                    } else {
                        "喝水".into()
                    },
                })),
                24 => drop(w.handle(Event::CancelQuickTimer)),
                25 => drop(w.handle(Event::DrinkTogether)),
                26 => drop(w.handle(Event::TodoAllCleared)),
                27 => {
                    let enable = match (r >> 16) % 3 {
                        0 => None,
                        1 => Some(true),
                        _ => Some(false),
                    };
                    w.handle(Event::ToggleBreathingGuide { enable });
                }
                28 => {
                    let enable = match (r >> 16) % 3 {
                        0 => None,
                        1 => Some(true),
                        _ => Some(false),
                    };
                    w.handle(Event::TogglePlant { enable });
                }
                29 => drop(w.handle(Event::WaterPlant)),
                _ => {}
            }

            w.handle(Event::Tick { now: ts });
            assert_mutual_exclusion(&w);
            assert_pose_finite(&w.pose(ts));
            assert_rig_finite(&w.rig_pose(ts));
            assert!((-200..=1080).contains(&w.pos.y), "猫咪位置异常悬空或穿透");

            let br = w.breathing_snapshot();
            assert!(br.phase_progress.is_finite() && (0.0..=1.0).contains(&br.phase_progress));
            assert!(br.cycle <= br.total_cycles);
            let pl = w.plant_snapshot();
            assert!(pl.sway_phase.is_finite() && (0.0..=1.0).contains(&pl.sway_phase));
            assert!(pl.watered_pulse.is_finite() && (0.0..=1.0).contains(&pl.watered_pulse));
            assert!(pl.anchor_offset_px.0.is_finite() && pl.anchor_offset_px.1.is_finite());
            assert!(pl.waterings >= prev_plant_waterings);
            prev_plant_waterings = pl.waterings;

            let curr = w.milestone_snapshot();
            assert_milestones_monotonic(prev_milestones, curr);
            prev_milestones = curr;

            let curr_ped = w.pedometer_snapshot();
            assert!(curr_ped.steps_today >= prev_ped.steps_today);
            assert!(curr_ped.distance_px_today >= prev_ped.distance_px_today);
            assert!(curr_ped.window_jumps_today >= prev_ped.window_jumps_today);
            prev_ped = curr_ped;

            let curr_timer = w.quick_timer_status(ts);
            assert!(curr_timer.completed_count >= prev_timer_completed);
            if curr_timer.active {
                assert!(curr_timer.remaining_ms <= curr_timer.total_ms);
            }
            prev_timer_completed = curr_timer.completed_count;
        }
    }
}

#[test]
fn stationary_activity_lock_holds_pos_x_for_120_ticks() {
    type Starter<'a> = (&'a str, &'a dyn Fn(&mut World));
    let starters: [Starter<'_>; 7] = [
        ("peek_box", &|w| {
            drop(w.handle(Event::PeekBox(PeekBoxCommand::Start)))
        }),
        ("sunbath", &|w| drop(w.handle(Event::Sunbath))),
        ("scratch", &|w| drop(w.handle(Event::ScratchBreak))),
        ("water_bowl", &|w| {
            w.handle(Event::DrinkTogether);
            for step in 1..=3 {
                w.handle(Event::Tick {
                    now: MonoMs(1_000 + step * 250),
                });
            }
        }),
        ("nest", &|w| {
            w.handle(Event::PlaceNest(Some(800)));
            w.handle(Event::NapInNest);
        }),
        ("treat", &|w| {
            drop(w.handle(Event::FeedTreat(TreatKind::Fish)))
        }),
        ("breathing", &|w| {
            w.handle(Event::ToggleBreathingGuide { enable: Some(true) });
        }),
    ];
    for (label, start) in starters {
        let mut w = make_world(2026_1077);
        w.set_wander(crate::behavior::WanderFrequency::Normal);
        start(&mut w);
        assert!(
            w.has_stationary_activity_lock(),
            "{label}: 应激活原地演出位移锁"
        );
        let start_x = w.pos.x;
        let mut t = 2_000u64;
        for _ in 0..120 {
            t += 33;
            w.handle(Event::Tick { now: MonoMs(t) });
            if w.has_stationary_activity_lock() {
                assert_eq!(w.pos.x, start_x, "{label}: 原地演出期间 pos.x 漂移");
            }
        }
    }
}
