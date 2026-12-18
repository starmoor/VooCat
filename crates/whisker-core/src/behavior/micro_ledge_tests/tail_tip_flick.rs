//! ID-39 尾尖轻勾（`TailTipFlick`）微动作规格、Quiet 门控、通道互斥、情绪调制与姿态边界回归测试。

use crate::affect::Affect;

use super::*;

#[test]
fn tail_tip_flick_parse_spec_mutex_affect_and_quiet() {
    assert_eq!(
        (MICRO_COUNT, MicroId::ALL[21], MicroId::TailTipFlick.index()),
        (22, MicroId::TailTipFlick, 21)
    );
    assert_eq!(MicroId::TailTipFlick.as_str(), "tail_tip_flick");
    for raw in ["tail_tip_flick", "tail-tip-flick", " TAIL_TIP_FLICK "] {
        assert_eq!(MicroId::parse(raw), Some(MicroId::TailTipFlick));
    }

    let s = MicroId::TailTipFlick.spec();
    assert_eq!(
        (s.group, s.blend),
        (MicroGroup::Detail, BlendMode::Additive)
    );
    assert!(s.speech.is_none() && s.allow_in_quiet);
    assert_eq!((s.min_host_elapsed_ms, s.cooldown_ms), (1200, 12_000));
    assert!((s.base_rate_per_sec - 0.05).abs() < 1e-6);
    assert_eq!(
        (
            s.envelope.attack_ms,
            s.envelope.hold_ms,
            s.envelope.release_ms
        ),
        (110, 340, 230)
    );
    assert_eq!(s.channels, ChannelMask::TAIL);
    assert!(s.channels.intersects(MicroId::TailGlance.spec().channels));
    assert!(s.channels.intersects(MicroId::TailWrap.spec().channels));
    assert!(
        !s.channels.intersects(
            ChannelMask::HEAD
                .union(ChannelMask::EYES)
                .union(ChannelMask::EARS)
                .union(ChannelMask::BODY)
                .union(ChannelMask::PAWS)
        )
    );
    assert!(!s.channels.intersects(MicroId::Sneeze.spec().channels));
    assert!(!s.channels.intersects(MicroId::SlowBlink.spec().channels));
    assert!(!s.channels.intersects(MicroId::EarTwitch.spec().channels));

    assert!(
        [Behavior::Idle, Behavior::Watch]
            .iter()
            .all(|&h| s.hosts.contains(h))
    );
    assert!(
        [
            Behavior::Walk,
            Behavior::Sleep,
            Behavior::Held,
            Behavior::Groom,
        ]
        .iter()
        .all(|&h| !s.hosts.contains(h))
    );

    let aff = |joy, fear, anger| {
        modulate::micro_affect_factor(Affect { joy, fear, anger }, MicroId::TailTipFlick)
    };
    let calm = aff(0.0, 0.0, 0.0);
    assert_eq!(calm, 1.0);
    assert!(calm < aff(0.3, 0.0, 0.0) && aff(0.3, 0.0, 0.0) < aff(0.9, 0.0, 0.0));
    assert!(aff(0.0, 0.8, 0.0) < aff(0.0, 0.3, 0.0) && aff(0.0, 0.3, 0.0) < calm);
    assert!(calm < aff(0.0, 0.0, 0.3) && aff(0.0, 0.0, 0.3) < aff(0.0, 0.0, 0.9));
    assert!(aff(1.0, 0.0, 1.0) <= 2.0 && aff(0.0, 1.0, 0.0) >= 0.35);

    let (mut runner, mut cds) = (MicroRunner::new(223), CooldownBook::new());
    let (p, n, mut fires, mut now) = (Personality::default(), Needs::default(), 0u32, 0u64);
    while now < 300_000 {
        now += 100;
        let ctx = MicroContext {
            host: Behavior::Idle,
            host_elapsed_ms: now + 5_000,
            now: MonoMs(now),
            dt_ms: 100,
            policy: AmbientPolicy::Quiet,
            personality: &p,
            needs: &n,
            age_months: 12.0,
            activity: 0.0,
            recent_pet_60s: false,
            near_window_ledge: false,
            affect: Affect::default(),
        };
        if runner.tick(&ctx, &mut cds).triggered_detail == Some(MicroId::TailTipFlick) {
            fires += 1;
        }
    }
    assert!(fires >= 1, "安静模式下 TailTipFlick 应允许在 Idle 正常触发");

    let (mut sleep_runner, mut sleep_cds) = (MicroRunner::new(223), CooldownBook::new());
    for step in 1..=200u64 {
        let ctx = MicroContext {
            host: Behavior::Sleep,
            host_elapsed_ms: 10_000 + step * 100,
            now: MonoMs(step * 100),
            dt_ms: 100,
            policy: AmbientPolicy::Normal,
            personality: &p,
            needs: &n,
            age_months: 12.0,
            activity: 0.0,
            recent_pet_60s: false,
            near_window_ledge: false,
            affect: Affect::default(),
        };
        assert_ne!(
            sleep_runner.tick(&ctx, &mut sleep_cds).triggered_detail,
            Some(MicroId::TailTipFlick)
        );
    }
}

#[test]
fn tail_tip_flick_envelope_variants_and_non_finite_guard() {
    let total = MicroId::TailTipFlick.spec().envelope.total_ms();
    assert_eq!(total, 680);

    let mut mid_wags = [0.0f32; 3];
    for variant in 0..3u8 {
        let base = Pose::default();
        let (mut min_wag, mut max_wag) = (f32::INFINITY, f32::NEG_INFINITY);
        for elapsed_ms in (0..=total).step_by(20).chain([u64::MAX]) {
            let mut pose = base;
            apply_micro(
                ActiveMicro {
                    id: MicroId::TailTipFlick,
                    elapsed_ms,
                    variant,
                },
                &mut pose,
            );
            assert!(
                pose.tail_wag.is_finite()
                    && pose.tail_lift.is_finite()
                    && pose.tail_wag.abs() <= 20.0
                    && (0.0..=10.0).contains(&pose.tail_lift)
            );
            assert_eq!(
                (
                    pose.head_dx,
                    pose.head_dy,
                    pose.head_tilt,
                    pose.ear_l,
                    pose.ear_r,
                    pose.eye_open,
                    pose.body_dy,
                    pose.body_squash,
                    pose.paw_lift,
                    pose.leg_lift,
                ),
                (
                    base.head_dx,
                    base.head_dy,
                    base.head_tilt,
                    base.ear_l,
                    base.ear_r,
                    base.eye_open,
                    base.body_dy,
                    base.body_squash,
                    base.paw_lift,
                    base.leg_lift,
                )
            );
            if elapsed_ms == 0 || elapsed_ms >= total {
                assert_eq!(
                    (pose.tail_wag, pose.tail_lift),
                    (base.tail_wag, base.tail_lift)
                );
            } else if (110..450).contains(&elapsed_ms) {
                assert!(pose.tail_lift > 0.0);
                if variant == 1 {
                    assert!(pose.tail_wag < 0.0);
                } else {
                    assert!(pose.tail_wag > 0.0);
                }
                min_wag = min_wag.min(pose.tail_wag);
                max_wag = max_wag.max(pose.tail_wag);
            }
            if elapsed_ms == 280 {
                mid_wags[variant as usize] = pose.tail_wag;
            }
        }
        assert!(
            max_wag - min_wag > 2.5,
            "hold 段应体现轻勾/微停或二次轻抖起伏 (variant={variant})"
        );
    }
    assert!(mid_wags[0] > 0.0 && mid_wags[1] < 0.0 && (mid_wags[0] - mid_wags[2]).abs() > 0.5);

    let mut nan_p = Pose {
        tail_wag: f32::NAN,
        tail_lift: f32::INFINITY,
        ..Pose::default()
    };
    apply_micro(
        ActiveMicro {
            id: MicroId::TailTipFlick,
            elapsed_ms: 280,
            variant: 2,
        },
        &mut nan_p,
    );
    assert!(nan_p.tail_wag.is_finite() && nan_p.tail_lift.is_finite());

    let mut end_nan = Pose {
        tail_wag: f32::NEG_INFINITY,
        tail_lift: f32::NAN,
        ..Pose::default()
    };
    apply_micro(
        ActiveMicro {
            id: MicroId::TailTipFlick,
            elapsed_ms: total,
            variant: 0,
        },
        &mut end_nan,
    );
    assert!(end_nan.tail_wag.is_infinite() && end_nan.tail_lift.is_nan());
}
