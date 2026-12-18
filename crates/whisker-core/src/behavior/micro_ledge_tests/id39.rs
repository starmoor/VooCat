//! ID-39 真实猫写生微动作（`BackRipple` 与 `LoafTuck`）规格、安静模式、情绪调制与姿态边界回归测试。

use crate::affect::Affect;

use super::*;

fn count_quiet_fires(seed: u64, target: MicroId) -> u32 {
    let (mut runner, mut cds) = (MicroRunner::new(seed), CooldownBook::new());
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
        if runner.tick(&ctx, &mut cds).triggered_detail == Some(target) {
            fires += 1;
        }
    }
    fires
}

fn assert_id39_spec(
    id: MicroId,
    (idx, key): (usize, &str),
    cooldown_ms: u64,
    rate: f32,
    env: (u32, u32, u32),
    channels: ChannelMask,
    seed: u64,
) -> u64 {
    assert_eq!((MICRO_COUNT, MicroId::ALL[idx], id.index()), (22, id, idx));
    assert_eq!(id.as_str(), key);
    let hyphen = key.replace('_', "-");
    let upper = format!(" {} ", key.to_ascii_uppercase());
    for raw in [key, hyphen.as_str(), upper.as_str()] {
        assert_eq!(MicroId::parse(raw), Some(id));
    }
    let s = id.spec();
    assert_eq!(
        (s.group, s.blend),
        (MicroGroup::Detail, BlendMode::Additive)
    );
    assert!(s.speech.is_none() && s.allow_in_quiet);
    assert_eq!((s.min_host_elapsed_ms, s.cooldown_ms), (1500, cooldown_ms));
    assert!((s.base_rate_per_sec - rate).abs() < 1e-6);
    assert_eq!(
        (
            s.envelope.attack_ms,
            s.envelope.hold_ms,
            s.envelope.release_ms
        ),
        env
    );
    assert_eq!(s.channels, channels);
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
            Behavior::Groom
        ]
        .iter()
        .all(|&h| !s.hosts.contains(h))
    );
    assert!(
        count_quiet_fires(seed, id) >= 1,
        "安静模式下 {id:?} 应允许正常触发"
    );
    s.envelope.total_ms()
}

fn aff(id: MicroId, joy: f32, fear: f32, anger: f32) -> f32 {
    modulate::micro_affect_factor(Affect { joy, fear, anger }, id)
}

#[test]
fn back_ripple_parse_spec_quiet_affect_and_pose() {
    let total = assert_id39_spec(
        MicroId::BackRipple,
        (16, "back_ripple"),
        16_000,
        0.035,
        (70, 280, 110),
        ChannelMask::BODY
            .union(ChannelMask::EARS)
            .union(ChannelMask::TAIL),
        97,
    );
    let (calm, fear, anger, joy) = (
        aff(MicroId::BackRipple, 0.0, 0.0, 0.0),
        aff(MicroId::BackRipple, 0.0, 0.8, 0.0),
        aff(MicroId::BackRipple, 0.0, 0.0, 0.8),
        aff(MicroId::BackRipple, 0.9, 0.0, 0.0),
    );
    assert_eq!(calm, 1.0);
    assert!(
        fear > calm && fear <= 2.0 && anger > calm && anger <= 2.0 && (0.35..calm).contains(&joy)
    );

    for variant in 0..3u8 {
        let base = Pose {
            eye_open: 1.0,
            ..Pose::default()
        };
        let (mut peak_puff, mut peak_arch) = (0.0f32, 0.0f32);
        for elapsed_ms in (0..=total).step_by(20).chain([u64::MAX]) {
            let mut p = base;
            apply_micro(
                ActiveMicro {
                    id: MicroId::BackRipple,
                    elapsed_ms,
                    variant,
                },
                &mut p,
            );
            assert!(
                p.spine_arch.is_finite()
                    && p.fur_puff.is_finite()
                    && p.ear_l.is_finite()
                    && p.ear_r.is_finite()
                    && p.tail_wag.is_finite()
                    && (0.0..=0.22).contains(&p.fur_puff)
            );
            assert_eq!(
                (p.eye_open, p.head_dy, p.paw_lift),
                (base.eye_open, base.head_dy, base.paw_lift)
            );
            if elapsed_ms == 0 || elapsed_ms >= total {
                assert_eq!(
                    (p.spine_arch, p.fur_puff, p.ear_l, p.ear_r, p.tail_wag),
                    (
                        base.spine_arch,
                        base.fur_puff,
                        base.ear_l,
                        base.ear_r,
                        base.tail_wag
                    )
                );
            } else if (70..350).contains(&elapsed_ms) {
                peak_puff = peak_puff.max(p.fur_puff);
                peak_arch = peak_arch.max(p.spine_arch - base.spine_arch);
                assert!(p.ear_l < base.ear_l && p.ear_r > base.ear_r);
            }
        }
        assert!(peak_puff > 0.08 && peak_puff <= 0.22 && peak_arch > 0.06);
    }
    let mut nan_p = Pose {
        spine_arch: f32::NAN,
        fur_puff: f32::INFINITY,
        ear_l: f32::NAN,
        ear_r: f32::NEG_INFINITY,
        tail_wag: f32::NAN,
        ..Pose::default()
    };
    apply_micro(
        ActiveMicro {
            id: MicroId::BackRipple,
            elapsed_ms: 180,
            variant: 1,
        },
        &mut nan_p,
    );
    assert!(
        nan_p.spine_arch.is_finite()
            && (0.0..=1.0).contains(&nan_p.fur_puff)
            && nan_p.ear_l.is_finite()
            && nan_p.ear_r.is_finite()
            && nan_p.tail_wag.is_finite()
    );
}

#[test]
fn loaf_tuck_parse_spec_quiet_affect_and_pose() {
    let total = assert_id39_spec(
        MicroId::LoafTuck,
        (17, "loaf_tuck"),
        18_000,
        0.04,
        (320, 960, 320),
        ChannelMask::PAWS
            .union(ChannelMask::BODY)
            .union(ChannelMask::EARS),
        109,
    );
    let (calm, joy, fear, anger) = (
        aff(MicroId::LoafTuck, 0.0, 0.0, 0.0),
        aff(MicroId::LoafTuck, 0.9, 0.0, 0.0),
        aff(MicroId::LoafTuck, 0.0, 0.8, 0.0),
        aff(MicroId::LoafTuck, 0.0, 0.0, 0.8),
    );
    assert_eq!(calm, 1.0);
    assert!(
        joy > calm && joy <= 2.0 && (0.35..calm).contains(&fear) && (0.35..calm).contains(&anger)
    );

    for variant in 0..3u8 {
        let base = Pose {
            eye_open: 1.0,
            paw_spread: 0.4,
            ..Pose::default()
        };
        for elapsed_ms in (0..=total).step_by(40).chain([u64::MAX]) {
            let mut p = base;
            apply_micro(
                ActiveMicro {
                    id: MicroId::LoafTuck,
                    elapsed_ms,
                    variant,
                },
                &mut p,
            );
            assert!(
                p.leg_dx[0].is_finite()
                    && p.leg_dx[1].is_finite()
                    && p.leg_lift[0].is_finite()
                    && p.leg_lift[1].is_finite()
                    && p.paw_lift[0].is_finite()
                    && p.paw_lift[1].is_finite()
                    && (0.0..=1.0).contains(&p.paw_spread)
                    && p.body_squash.is_finite()
                    && p.body_squash >= 0.65
                    && p.body_dy.is_finite()
                    && p.spine_arch.is_finite()
                    && p.ear_l.is_finite()
                    && p.ear_r.is_finite()
            );
            assert_eq!(
                (
                    p.tail_lift,
                    p.tail_wag,
                    p.eye_open,
                    p.head_dy,
                    p.head_tilt,
                    &p.leg_lift[2..],
                    &p.leg_dx[2..]
                ),
                (
                    base.tail_lift,
                    base.tail_wag,
                    base.eye_open,
                    base.head_dy,
                    base.head_tilt,
                    &base.leg_lift[2..],
                    &base.leg_dx[2..]
                )
            );
            if elapsed_ms == 0 || elapsed_ms >= total {
                assert_eq!(
                    (
                        p.leg_dx,
                        p.leg_lift,
                        p.paw_lift,
                        p.paw_spread,
                        p.body_squash,
                        p.body_dy,
                        p.spine_arch,
                        p.ear_l,
                        p.ear_r
                    ),
                    (
                        base.leg_dx,
                        base.leg_lift,
                        base.paw_lift,
                        base.paw_spread,
                        base.body_squash,
                        base.body_dy,
                        base.spine_arch,
                        base.ear_l,
                        base.ear_r
                    )
                );
            } else if (320..1280).contains(&elapsed_ms) {
                assert!(p.leg_dx[0] < base.leg_dx[0] && p.leg_dx[1] < base.leg_dx[1]);
                assert!(p.paw_lift[0] > base.paw_lift[0] && p.paw_lift[1] > base.paw_lift[1]);
                assert!(p.paw_spread < 1e-4 && p.body_squash < base.body_squash);
                assert!(p.body_dy > base.body_dy && p.spine_arch > base.spine_arch);
                assert!(p.ear_l < base.ear_l && p.ear_r > base.ear_r);
            }
        }
    }
    let mut nan_p = Pose {
        leg_dx: [f32::NAN, f32::INFINITY, 0.0, 0.0],
        leg_lift: [f32::NEG_INFINITY, f32::NAN, 0.0, 0.0],
        paw_lift: [f32::NAN, f32::INFINITY],
        paw_spread: f32::NAN,
        body_squash: f32::NAN,
        body_dy: f32::INFINITY,
        spine_arch: f32::NEG_INFINITY,
        ear_l: f32::NAN,
        ear_r: f32::INFINITY,
        ..Pose::default()
    };
    apply_micro(
        ActiveMicro {
            id: MicroId::LoafTuck,
            elapsed_ms: 800,
            variant: 1,
        },
        &mut nan_p,
    );
    assert!(
        nan_p.leg_dx[0].is_finite()
            && nan_p.leg_dx[1].is_finite()
            && nan_p.leg_lift[0].is_finite()
            && nan_p.leg_lift[1].is_finite()
            && nan_p.paw_lift[0].is_finite()
            && nan_p.paw_lift[1].is_finite()
            && (0.0..=1.0).contains(&nan_p.paw_spread)
            && nan_p.body_squash.is_finite()
            && nan_p.body_squash >= 0.65
            && nan_p.body_dy.is_finite()
            && nan_p.spine_arch.is_finite()
            && nan_p.ear_l.is_finite()
            && nan_p.ear_r.is_finite()
    );
}
