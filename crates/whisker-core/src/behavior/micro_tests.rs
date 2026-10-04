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
    spec::{AmbientPolicy, BEHAVIOR_COUNT, ChannelMask, GazeOverride},
    state::CooldownBook,
};

const ALL_BEHAVIORS: [Behavior; BEHAVIOR_COUNT] = [
    Behavior::Sleep,
    Behavior::Idle,
    Behavior::Walk,
    Behavior::Watch,
    Behavior::ChaseCursor,
    Behavior::ChasePeer,
    Behavior::Pounce,
    Behavior::Type,
    Behavior::Stretch,
    Behavior::Greet,
    Behavior::Nuzzle,
    Behavior::Held,
    Behavior::Drop,
    Behavior::Groom,
    Behavior::Yawn,
];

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
            activity: 0.9,
            recent_pet_60s: recent_pet,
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
        for host in ALL_BEHAVIORS {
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
    b.end_drag(
        Some(MonoMs(300)),
        0.0,
        Rect::new(400, 400, 192, 288),
        Rect::new(0, 0, 1920, 1040),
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
    assert_eq!(b.gaze_override(), GazeOverride::Fixed(-0.88, 0.35));
    b.stop_for_privacy(MonoMs(500));
    assert!(!b.micros.has_active());
    assert_eq!(b.gaze_override(), GazeOverride::Auto);
}

#[test]
fn scruff_struggle_sets_held_struggled_and_dream_kick_never_wakes_sleep() {
    let mut b = BehaviorState::new(Point::new(400, 752), 13);
    let perception = Perception::new();
    let c = Context {
        perception: &perception,
        needs: Needs {
            happiness: 20.0,
            fatigue: 80.0,
            ..Needs::default()
        },
        personality: Personality {
            lively: 95.0,
            affectionate: 10.0,
            curious: 50.0,
            chill: 10.0,
        },
        window: Rect::new(400, 300, 192, 288),
        work: Rect::new(0, 0, 1920, 1040),
        scale: 1.0,
        peers: &[],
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
        lively: 95.0,
        affectionate: 15.0,
        curious: 60.0,
        chill: 15.0,
    };
    let docile = Personality {
        lively: 15.0,
        affectionate: 95.0,
        curious: 40.0,
        chill: 95.0,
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
        modulate::scruff_struggle_mod(&spicy, &grumpy, false)
            > modulate::scruff_struggle_mod(&docile, &happy, true) * 4.0
    );
    assert!(
        modulate::held_curl_mod(&docile, &happy) > modulate::held_curl_mod(&spicy, &grumpy) * 2.0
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
