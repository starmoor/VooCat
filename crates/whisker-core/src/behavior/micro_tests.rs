//! 微动作运行时单元测试：帧率无关性（INV-A1）、通道互斥（INV-A5）、调制单调性（INV-A8）与数值健壮性（INV-A10）。

use crate::{
    geom::{Point, Rect},
    perceive::Perception,
    pose::Pose,
    stats::{Needs, Personality},
    time::MonoMs,
};

use super::{
    ActionPayload, Behavior, BehaviorState, Context,
    micro::{ActiveMicro, BlendMode, MICRO_COUNT, MicroContext, MicroId, MicroRunner},
    modulate,
    spec::{AmbientPolicy, ChannelMask, GazeOverride},
    state::{ActionPayload as Payload, CooldownBook, PlanStep, StepFail, WalkPurpose},
};

fn simulate_host(
    seed: u64,
    host: Behavior,
    dt_ms: u64,
    total_ms: u64,
    personality: &Personality,
    needs: &Needs,
    recent_pet: bool,
) -> [u32; MICRO_COUNT] {
    let mut runner = MicroRunner::new(seed);
    let mut cooldowns = CooldownBook::new();
    let mut counts = [0u32; MICRO_COUNT];
    let mut now = 0u64;
    let mut host_elapsed = 60_000u64;
    while now < total_ms {
        now += dt_ms;
        host_elapsed += dt_ms;
        let ctx = MicroContext {
            host,
            host_elapsed_ms: host_elapsed,
            now: MonoMs(now),
            dt_ms,
            policy: AmbientPolicy::Normal,
            personality,
            needs,
            age_months: 12.0,
            activity: 0.9,
            recent_pet_60s: recent_pet,
            near_window_ledge: true,
            affect: crate::affect::Affect::default(),
        };
        let tick = runner.tick(&ctx, &mut cooldowns);
        if let Some(id) = tick.triggered_detail {
            counts[id.index()] += 1;
        }
        if let Some(id) = tick.triggered_expressive {
            counts[id.index()] += 1;
        }
        // INV-A5: 两槽位活跃时通道永不重叠，且均属于当前宿主。
        if let Some(d) = runner.detail_slot {
            assert!(d.id.spec().hosts.contains(host));
            if let Some(e) = runner.expressive_slot {
                assert!(e.id.spec().hosts.contains(host));
                assert!(
                    !d.id.spec().channels.intersects(e.id.spec().channels),
                    "通道重叠: {:?} vs {:?}",
                    d.id,
                    e.id
                );
            }
        }
    }
    counts
}

#[test]
fn inv_a1_framerate_invariance_across_8_16_33ms() {
    let p = Personality::default();
    let n = Needs::default();
    let duration = 30 * 60_000u64; // 30 分钟
    let hosts = [
        Behavior::Idle,
        Behavior::Held,
        Behavior::Walk,
        Behavior::Sleep,
        Behavior::Type,
        Behavior::Groom,
    ];
    let mut sum_8 = [0u32; MICRO_COUNT];
    let mut sum_16 = [0u32; MICRO_COUNT];
    let mut sum_33 = [0u32; MICRO_COUNT];
    for host in hosts {
        let c8 = simulate_host(101, host, 8, duration, &p, &n, false);
        let c16 = simulate_host(101, host, 16, duration, &p, &n, false);
        let c33 = simulate_host(101, host, 33, duration, &p, &n, false);
        for i in 0..MICRO_COUNT {
            sum_8[i] += c8[i];
            sum_16[i] += c16[i];
            sum_33[i] += c33[i];
        }
    }
    for id in MicroId::ALL {
        let i = id.index();
        let vals = [sum_8[i], sum_16[i], sum_33[i]];
        assert!(vals[1] > 0, "{id:?} 在 30 分钟回放中一次未触发");
        for &(a, b) in &[(vals[0], vals[1]), (vals[1], vals[2]), (vals[0], vals[2])] {
            let diff = a.abs_diff(b) as f64;
            let tol = 4.5 * (a.max(b).max(1) as f64).sqrt() + 4.0;
            assert!(
                diff <= tol,
                "{id:?} 帧率偏差过大: 8ms={} 16ms={} 33ms={} (diff={diff:.1} > tol={tol:.1})",
                vals[0],
                vals[1],
                vals[2]
            );
        }
    }
}

#[test]
fn inv_a5_specs_are_valid_and_disjoint_from_busy_channels() {
    for (idx, id) in MicroId::ALL.iter().enumerate() {
        assert_eq!(id.index(), idx);
        let spec = id.spec();
        assert_eq!(spec.id, *id);
        assert!(spec.base_rate_per_sec > 0.0 && spec.base_rate_per_sec.is_finite());
        assert!(spec.envelope.total_ms() > 0);
        assert_ne!(spec.channels, ChannelMask::NONE);
        let mut has_host = false;
        for host in Behavior::ALL {
            if spec.hosts.contains(host) {
                has_host = true;
                if spec.blend == BlendMode::Override {
                    assert!(
                        !spec.channels.intersects(host.spec().busy_channels),
                        "{id:?} (Override) 与宿主 {host:?} 的 busy_channels 冲突"
                    );
                }
            }
        }
        assert!(has_host, "{id:?} 未声明任何宿主");
    }
}

#[test]
fn inv_a5_host_switch_and_privacy_immediately_clear_incompatible_slots() {
    let mut b = BehaviorState::new(Point::new(400, 752), 7);
    b.start_drag(Some(MonoMs(100)));
    b.micros.expressive_slot = Some(ActiveMicro {
        id: MicroId::ScruffStruggle,
        elapsed_ms: 200,
        variant: 0,
    });
    // 松手进入 Drop 后立刻清除 Held 专属微动作。
    let terrain = crate::terrain::TerrainMap::new(
        0,
        Rect::new(0, 0, 1920, 1040),
        Rect::new(0, 0, 192, 288),
        1.0,
    );
    b.end_drag(
        Some(MonoMs(300)),
        0.0,
        Rect::new(400, 400, 192, 288),
        &terrain,
        1.0,
    );
    assert_eq!(b.current, Behavior::Drop);
    assert!(b.micros.expressive_slot.is_none());

    // 隐私捂眼立刻清空双槽位。
    b.cancel_physical(MonoMs(400));
    b.micros.detail_slot = Some(ActiveMicro {
        id: MicroId::EarTwitch,
        elapsed_ms: 50,
        variant: 0,
    });
    b.micros.expressive_slot = Some(ActiveMicro {
        id: MicroId::TailGlance,
        elapsed_ms: 300,
        variant: 0,
    });
    assert_eq!(
        b.gaze_override(MonoMs(500)),
        GazeOverride::Fixed(-0.88, 0.35)
    );
    b.stop_for_privacy(MonoMs(500));
    assert!(!b.micros.has_active());
    assert_eq!(b.gaze_override(MonoMs(500)), GazeOverride::Auto);
}

#[test]
fn scruff_struggle_sets_held_struggled_and_dream_kick_never_wakes_sleep() {
    let mut b = BehaviorState::new(Point::new(400, 752), 13);
    let perception = Perception::new();
    let terrain = crate::terrain::TerrainMap::new(
        0,
        Rect::new(0, 0, 1920, 1040),
        Rect::new(0, 0, 192, 288),
        1.0,
    );
    let c = Context {
        perception: &perception,
        needs: Needs {
            happiness: 20.0,
            fatigue: 80.0,
            ..Needs::default()
        },
        personality: Personality {
            temperament: 95.0,
            affectionate: 10.0,
            curious: 50.0,
        },
        age_months: 12.0,
        window: Rect::new(400, 300, 192, 288),
        work: Rect::new(0, 0, 1920, 1040),
        scale: 1.0,
        peers: &[],
        terrain: &terrain,
        support: None,
        window_terrain: true,
        do_not_disturb: false,
        dnd_span: None,
        jump_envelope: crate::terrain::JumpEnvelope::DEV_FIXED,
        max_jump_hops: crate::terrain::MAX_JUMP_HOPS,
        action_weights: super::ActionWeights::DEV_FIXED,
        use_fixed_action_weights: super::USE_FIXED_DEV_WEIGHTS,
        window_pass_mode: super::WindowPassMode::Block,
        allow_pass_without_exit: false,
        affect: crate::affect::Affect::default(),
    };
    b.start_drag(Some(MonoMs(0)));
    for i in 1..=400u64 {
        b.tick(MonoMs(i * 100), 100, &c);
    }
    assert!(
        matches!(
            b.runner.active.payload,
            ActionPayload::Held { struggled: true }
        ),
        "高活泼低心情猫被拎起 40s 应触发挣扎并标记 struggled"
    );

    // 睡觉期间 DreamKick 不会唤醒且不改写 eye_open。
    b.cancel_physical(MonoMs(50_000));
    b.current = Behavior::Sleep;
    b.runner.active.behavior = Behavior::Sleep;
    b.runner.active.started = Some(MonoMs(50_000));
    b.runner.active.deadline = Some(MonoMs(900_000));
    b.micros.expressive_slot = Some(ActiveMicro {
        id: MicroId::DreamKick,
        elapsed_ms: 200,
        variant: 1,
    });
    let pose = b.pose(MonoMs(100_000), &Pose::default());
    assert_eq!(b.current, Behavior::Sleep);
    assert_eq!(pose.eye_open, 0.0);
    let _ = c;
}

#[test]
fn inv_a8_modulation_bounds_and_held_monotonicity() {
    // 分项与总乘积钳制检查。
    assert_eq!(modulate::clamp_mod(99.0, 99.0), 3.0);
    assert_eq!(modulate::clamp_mod(-5.0, -5.0), 0.25);
    assert_eq!(modulate::clamp_mod(f32::NAN, f32::INFINITY), 1.0);
    assert_eq!(modulate::clamp_mod(10.0, 1.0), 1.8);
    assert_eq!(modulate::clamp_mod(1.0, 0.01), 0.3);

    let spicy = Personality {
        temperament: 95.0,
        affectionate: 15.0,
        curious: 60.0,
    };
    let docile = Personality {
        temperament: 15.0,
        affectionate: 95.0,
        curious: 40.0,
    };
    let grumpy = Needs {
        happiness: 20.0,
        fatigue: 80.0,
        ..Needs::default()
    };
    let happy = Needs {
        happiness: 90.0,
        fatigue: 15.0,
        ..Needs::default()
    };
    assert!(
        modulate::scruff_struggle_mod(&spicy, 95.0, &grumpy, false)
            > modulate::scruff_struggle_mod(&docile, 15.0, &happy, true) * 4.0
    );
    assert!(
        modulate::held_curl_mod(&docile, 15.0, &happy)
            > modulate::held_curl_mod(&spicy, 95.0, &grumpy) * 2.0
    );

    let spicy_counts = simulate_host(55, Behavior::Held, 50, 60 * 60_000, &spicy, &grumpy, false);
    let docile_counts = simulate_host(55, Behavior::Held, 50, 60 * 60_000, &docile, &happy, true);
    assert!(
        spicy_counts[MicroId::ScruffStruggle.index()]
            > docile_counts[MicroId::ScruffStruggle.index()] * 2
    );
    assert!(docile_counts[MicroId::HeldCurl.index()] > spicy_counts[MicroId::HeldCurl.index()] * 2);
}

#[test]
fn inv_a10_nan_and_inf_rates_are_zeroed_and_poses_stay_finite() {
    let mut runner = MicroRunner::new(9);
    let bad = [
        (MicroId::Sneeze, f32::NAN),
        (MicroId::Stumble, f32::INFINITY),
        (MicroId::TailGlance, f32::NEG_INFINITY),
        (MicroId::EarTwitch, -10.0),
    ];
    for _ in 0..500 {
        assert!(runner.sample_candidates(&bad, 0.25).is_none());
    }
    assert!(
        runner
            .sample_candidates(&[(MicroId::EarTwitch, 100.0)], f64::NAN)
            .is_none()
    );

    // 所有 9 个微动作的曲线输出在全生命周期内均保持有限。
    for id in MicroId::ALL {
        let total = id.spec().envelope.total_ms();
        for variant in 0..3u8 {
            for frac in [0.0f32, 0.25, 0.5, 0.8, 1.0] {
                runner.clear();
                runner.expressive_slot = Some(ActiveMicro {
                    id,
                    elapsed_ms: (total as f32 * frac) as u64,
                    variant,
                });
                let mut pose = Pose::default();
                runner.apply(&mut pose);
                assert!(pose.head_tilt.is_finite());
                assert!(pose.body_squash.is_finite());
                assert!(pose.ear_l.is_finite());
                assert!(pose.ear_r.is_finite());
                assert!(pose.tail_wag.is_finite());
                assert!(pose.sanitized().body_squash.is_finite());
            }
        }
    }
}

#[test]
fn dream_kick_moves_paws_in_lie_ik() {
    use crate::{pose::BodyMode, rig::RigPose};

    let base = Pose {
        mode: BodyMode::Lie,
        ..Pose::default()
    };
    let rig_base = RigPose::from_pose(&base);
    let mut kicked_front = base;
    let mut runner = MicroRunner::new(1);
    // total_ms = 700，sin(u * 4π) 的首个峰值落在 u = 1/8（约 88ms；175ms 恰好是过零点）。
    runner.expressive_slot = Some(ActiveMicro {
        id: MicroId::DreamKick,
        elapsed_ms: 88,
        variant: 0,
    });
    runner.apply(&mut kicked_front);
    let rig_front = RigPose::from_pose(&kicked_front);
    let moved_front = (0..2).any(|i| {
        (rig_front.legs[i].paw[0] - rig_base.legs[i].paw[0]).abs() > 0.01
            || (rig_front.legs[i].paw[1] - rig_base.legs[i].paw[1]).abs() > 0.01
    });
    assert!(moved_front, "DreamKick variant 0 应在 Lie IK 下带动前爪");

    let mut kicked_hind = base;
    runner.expressive_slot = Some(ActiveMicro {
        id: MicroId::DreamKick,
        elapsed_ms: 88,
        variant: 1,
    });
    runner.apply(&mut kicked_hind);
    let rig_hind = RigPose::from_pose(&kicked_hind);
    let moved_hind = (2..4).any(|i| {
        (rig_hind.legs[i].paw[0] - rig_base.legs[i].paw[0]).abs() > 0.01
            || (rig_hind.legs[i].paw[1] - rig_base.legs[i].paw[1]).abs() > 0.01
    });
    assert!(moved_hind, "DreamKick variant 1 应在 Lie IK 下带动后爪");
}

#[test]
fn flipped_tail_glance_and_groom_pause_keep_local_gaze_sign() {
    use crate::rig::RigPose;

    let mut b = BehaviorState::new(Point::new(400, 752), 3);
    b.facing_left = true;
    b.micros.expressive_slot = Some(ActiveMicro {
        id: MicroId::TailGlance,
        elapsed_ms: 300,
        variant: 0,
    });
    assert_eq!(
        b.gaze_override(MonoMs(300)),
        GazeOverride::Fixed(0.88, 0.35)
    );
    let mut pose = Pose {
        flip: true,
        ..Pose::default()
    };
    b.micros.apply(&mut pose);
    assert!((pose.gaze_x - 0.88).abs() < 1e-4);
    assert!(
        RigPose::from_pose(&pose).gaze_x < 0.0,
        "回头看尾局部视线应为负"
    );

    // 竖腿舔毛中段（hind_antenna > 0.15）RigPose 不再二次取反，GroomPause 保持正值 +0.82。
    b.runner.active.started = Some(MonoMs(0));
    b.runner.active.deadline = Some(MonoMs(5000));
    b.runner.active.payload = Payload::Groom {
        style: super::GroomStyle::HindLeg,
    };
    b.micros.expressive_slot = Some(ActiveMicro {
        id: MicroId::GroomPause,
        elapsed_ms: 300,
        variant: 0,
    });
    assert_eq!(
        b.gaze_override(MonoMs(1000)),
        GazeOverride::Fixed(0.82, -0.10)
    );
    // 淡入末端（hind_antenna <= 0.15）须与 pose 同步取反为 -0.82。
    assert_eq!(
        b.gaze_override(MonoMs(20)),
        GazeOverride::Fixed(-0.82, -0.10)
    );
}

#[test]
fn subpixel_walk_accumulates_remainder_and_moves_at_low_scale() {
    let perception = Perception::new();
    let work = Rect::new(0, 0, 1920, 1040);
    let win = Rect::new(0, 0, 48, 72);
    let y = super::floor_y(&work, &win);
    let mut b = BehaviorState::new(Point::new(100, y), 5);
    let terrain = crate::terrain::TerrainMap::new(0, work, win, 0.25);
    let mut x = 100;
    let ctx_at = |x: i32| Context {
        perception: &perception,
        needs: Needs::default(),
        personality: Personality::default(),
        age_months: 12.0,
        window: Rect::new(x, y, win.w, win.h),
        work,
        scale: 0.25,
        peers: &[],
        terrain: &terrain,
        support: Some(crate::terrain::SurfaceId::WorkFloor(0)),
        window_terrain: true,
        do_not_disturb: false,
        dnd_span: None,
        jump_envelope: crate::terrain::JumpEnvelope::DEV_FIXED,
        max_jump_hops: crate::terrain::MAX_JUMP_HOPS,
        action_weights: super::ActionWeights::DEV_FIXED,
        use_fixed_action_weights: super::USE_FIXED_DEV_WEIGHTS,
        window_pass_mode: super::WindowPassMode::Block,
        allow_pass_without_exit: false,
        affect: crate::affect::Affect::default(),
    };
    // scale=0.25, dt=16ms -> 单拍位移 85 * 0.25 * 0.016 = 0.34px < 0.5px。
    let c0 = ctx_at(x);
    b.enter_step(
        PlanStep::new(
            Behavior::Walk,
            Payload::walk(Point::new(140, y), WalkPurpose::Wander),
            StepFail::Abort,
        ),
        MonoMs(0),
        &c0,
    );
    for i in 1..=200u64 {
        let c = ctx_at(x);
        let out = b.tick(MonoMs(i * 16), 16, &c);
        if let Some(p) = out.move_to {
            x = p.x;
        }
        if b.current != Behavior::Walk {
            break;
        }
    }
    assert!(x > 120, "亚像素余数累积后应稳步前进，当前 x={x}");
}

#[test]
fn start_drag_clears_pending_quiet_blocks_interest_and_micro_clamps_dt() {
    use crate::{apps::Category, perceive::WindowInfo};

    let mut b = BehaviorState::new(Point::new(400, 752), 17);
    b.runner.pending = Some(super::ActionRequest::new(Behavior::Stretch, MonoMs(100)));
    let _ = b.runner.plan.push(PlanStep::new(
        Behavior::Yawn,
        Payload::None,
        StepFail::Abort,
    ));
    b.start_drag(Some(MonoMs(150)));
    assert!(b.runner.pending.is_none());
    assert!(b.runner.plan.is_empty());

    // Quiet 模式下靠近光标不攒兴趣。
    b.cancel_physical(MonoMs(200));
    let mut p = Perception::new();
    p.input_available = true;
    p.cursor = Some(Point::new(500, 820));
    p.cursor_speed = 900.0;
    p.windows.push(WindowInfo {
        id: 1,
        pid: 1,
        rect: Rect::new(0, 0, 1920, 1080),
        title: "fs".into(),
        app: "fs.exe".into(),
        category: Category::Other,
        minimized: false,
        fullscreen: true,
    });
    let terrain = crate::terrain::TerrainMap::new(
        0,
        Rect::new(0, 0, 1920, 1040),
        Rect::new(0, 0, 192, 288),
        1.0,
    );
    let c = Context {
        perception: &p,
        needs: Needs::default(),
        personality: Personality::default(),
        age_months: 12.0,
        window: Rect::new(400, 752, 192, 288),
        work: Rect::new(0, 0, 1920, 1040),
        scale: 1.0,
        peers: &[],
        terrain: &terrain,
        support: None,
        window_terrain: true,
        do_not_disturb: false,
        dnd_span: None,
        jump_envelope: crate::terrain::JumpEnvelope::DEV_FIXED,
        max_jump_hops: crate::terrain::MAX_JUMP_HOPS,
        action_weights: super::ActionWeights::DEV_FIXED,
        use_fixed_action_weights: super::USE_FIXED_DEV_WEIGHTS,
        window_pass_mode: super::WindowPassMode::Block,
        allow_pass_without_exit: false,
        affect: crate::affect::Affect::default(),
    };
    for i in 1..=30u64 {
        b.tick(MonoMs(200 + i * 50), 50, &c);
    }
    assert_eq!(b.interest, 0.0);
    assert_eq!(b.near_cursor_ms, 0);

    // MicroRunner 单拍 dt_ms 钳制到 250ms。
    let mut runner = MicroRunner::new(2);
    let mut cds = CooldownBook::new();
    runner.expressive_slot = Some(ActiveMicro {
        id: MicroId::TailGlance,
        elapsed_ms: 100,
        variant: 0,
    });
    let mctx = MicroContext {
        host: Behavior::Idle,
        host_elapsed_ms: 10_000,
        now: MonoMs(10_000),
        dt_ms: 5_000,
        policy: AmbientPolicy::Normal,
        personality: &c.personality,
        needs: &c.needs,
        age_months: 12.0,
        activity: 0.0,
        recent_pet_60s: false,
        near_window_ledge: false,
        affect: crate::affect::Affect::default(),
    };
    runner.tick(&mctx, &mut cds);
    assert_eq!(runner.expressive_slot.unwrap().elapsed_ms, 350);
}
