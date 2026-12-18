//! 慢眨眼（`SlowBlink`）与轻甩单爪（`PawShake`）包络、安静模式与边界回归测试。

use super::*;

#[test]
fn slow_blink_parse_spec_envelope_and_pose_stay_smooth_and_bounded() {
    use super::super::{
        micro::{BlendMode, MICRO_COUNT, MicroGroup},
        spec::ChannelMask,
    };

    assert_eq!(MICRO_COUNT, 16);
    assert_eq!(MicroId::ALL.len(), 16);
    assert_eq!(MicroId::ALL[11], MicroId::SlowBlink);
    assert_eq!(MicroId::SlowBlink.index(), 11);
    assert_eq!(MicroId::SlowBlink.as_str(), "slow_blink");
    assert_eq!(MicroId::parse("slow_blink"), Some(MicroId::SlowBlink));
    assert_eq!(MicroId::parse("slow-blink"), Some(MicroId::SlowBlink));
    assert_eq!(MicroId::parse(" SLOW_BLINK "), Some(MicroId::SlowBlink));

    let spec = MicroId::SlowBlink.spec();
    assert_eq!(spec.group, MicroGroup::Detail);
    assert_eq!(spec.blend, BlendMode::Additive);
    assert!(spec.speech.is_none());
    assert!(spec.allow_in_quiet);
    assert!(spec.channels.intersects(ChannelMask::EYES));
    assert!(spec.hosts.contains(Behavior::Idle));
    assert!(spec.hosts.contains(Behavior::Watch));
    assert!(spec.hosts.contains(Behavior::Groom));
    assert!(!spec.hosts.contains(Behavior::Walk));
    assert!(!spec.hosts.contains(Behavior::Sleep));
    assert!(!spec.hosts.contains(Behavior::Held));

    let env = spec.envelope;
    let total = env.total_ms();
    let mid_attack = u64::from(env.attack_ms) / 2;
    let hold_start = u64::from(env.attack_ms);
    let mid_hold = hold_start + u64::from(env.hold_ms) / 2;
    let mid_release = hold_start + u64::from(env.hold_ms) + u64::from(env.release_ms) / 2;

    for variant in 0..3u8 {
        let sample = |elapsed_ms| {
            let mut pose = Pose {
                eye_open: 1.0,
                ..Pose::default()
            };
            apply_micro(
                ActiveMicro {
                    id: MicroId::SlowBlink,
                    elapsed_ms,
                    variant,
                },
                &mut pose,
            );
            assert!(
                pose.eye_open.is_finite()
                    && pose.head_dy.is_finite()
                    && pose.head_tilt.is_finite()
                    && pose.ear_l.is_finite()
                    && pose.ear_r.is_finite(),
                "variant={variant} elapsed={elapsed_ms} 出现非有限值"
            );
            assert!((0.0..=1.0).contains(&pose.eye_open));
            assert!(pose.head_dy >= 0.0 && pose.head_dy <= 2.0);
            assert!(pose.head_tilt.abs() <= 2.5);
            assert!(pose.ear_l.abs() <= 5.0 && pose.ear_r.abs() <= 5.0);
            pose
        };

        let p0 = sample(0);
        let p_mid_a = sample(mid_attack);
        let p_hold_s = sample(hold_start);
        let p_hold_m = sample(mid_hold);
        let p_mid_r = sample(mid_release);
        let p_end = sample(total);
        let p_overflow = sample(u64::MAX);

        assert!((p0.eye_open - 1.0).abs() < 1e-6);
        assert!(p_mid_a.eye_open > 0.05 && p_mid_a.eye_open < 0.95);
        assert!(p_hold_s.eye_open < 1e-4 && p_hold_m.eye_open < 1e-4);
        assert!(p_mid_r.eye_open > 0.05 && p_mid_r.eye_open < 0.95);
        assert!((p_end.eye_open - 1.0).abs() < 1e-6);
        assert!((p_overflow.eye_open - 1.0).abs() < 1e-6);
        assert!(p_hold_m.head_dy > p0.head_dy);
        assert!(p_hold_m.ear_l < p0.ear_l && p_hold_m.ear_r > p0.ear_r);
    }

    // 原本半眯的眼睛只应进一步闭拢，绝不反常睁大。
    let mut squinted = Pose {
        eye_open: 0.3,
        ..Pose::default()
    };
    apply_micro(
        ActiveMicro {
            id: MicroId::SlowBlink,
            elapsed_ms: mid_attack,
            variant: 0,
        },
        &mut squinted,
    );
    assert!(squinted.eye_open >= 0.0 && squinted.eye_open < 0.3);
}

#[test]
fn slow_blink_allowed_in_quiet_and_modulated_by_affect() {
    use crate::affect::Affect;

    let mut runner = MicroRunner::new(29);
    let mut cds = CooldownBook::new();
    let p = Personality::default();
    let n = Needs::default();
    let mut fires = 0u32;
    let mut now = 0u64;
    while now < 180_000 {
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
        let tick = runner.tick(&ctx, &mut cds);
        if tick.triggered_detail == Some(MicroId::SlowBlink) {
            fires += 1;
        }
    }
    assert!(fires >= 1, "安静模式下 SlowBlink 应允许正常触发");

    let calm = super::super::modulate::micro_affect_factor(Affect::default(), MicroId::SlowBlink);
    let joy = super::super::modulate::micro_affect_factor(
        Affect {
            joy: 0.9,
            fear: 0.0,
            anger: 0.0,
        },
        MicroId::SlowBlink,
    );
    let fear = super::super::modulate::micro_affect_factor(
        Affect {
            joy: 0.0,
            fear: 0.8,
            anger: 0.0,
        },
        MicroId::SlowBlink,
    );
    let anger = super::super::modulate::micro_affect_factor(
        Affect {
            joy: 0.0,
            fear: 0.0,
            anger: 0.8,
        },
        MicroId::SlowBlink,
    );
    assert_eq!(calm, 1.0);
    assert!(joy > 1.0 && joy <= 2.0, "joy={joy}");
    assert!((0.35..1.0).contains(&fear), "fear={fear}");
    assert!((0.35..1.0).contains(&anger), "anger={anger}");
}

#[test]
fn paw_shake_envelope_and_oscillation_stay_bounded() {
    let total = MicroId::PawShake.spec().envelope.total_ms();
    for variant in 0..4u8 {
        let paw = (variant & 1) as usize;
        let other = 1 - paw;
        let base = Pose::default();
        let mut peak_lift = 0.0f32;
        let (mut min_dx, mut max_dx) = (f32::INFINITY, f32::NEG_INFINITY);
        for elapsed_ms in (0..=total).step_by(20).chain([u64::MAX]) {
            let mut pose = base;
            let active = ActiveMicro {
                id: MicroId::PawShake,
                elapsed_ms,
                variant,
            };
            apply_micro(active, &mut pose);
            let finite = pose.paw_lift[paw].is_finite()
                && pose.leg_lift[paw].is_finite()
                && pose.leg_dx[paw].is_finite()
                && pose.head_tilt.is_finite()
                && pose.body_tilt.is_finite();
            assert!(finite && (0.0..=1.0).contains(&pose.paw_spread));
            assert!(pose.paw_lift[paw] >= base.paw_lift[paw]);
            assert!(pose.leg_lift[paw] >= base.leg_lift[paw]);
            assert_eq!(pose.paw_lift[other], base.paw_lift[other]);
            assert_eq!(pose.leg_lift[other], base.leg_lift[other]);
            assert_eq!(pose.leg_lift[2..], base.leg_lift[2..]);
            assert_eq!(pose.ear_l, base.ear_l);
            assert_eq!(pose.ear_r, base.ear_r);
            if elapsed_ms == 0 || elapsed_ms >= total {
                assert_eq!(pose.paw_lift[paw], base.paw_lift[paw]);
                assert_eq!(pose.leg_dx[paw], base.leg_dx[paw]);
            } else if (100..520).contains(&elapsed_ms) {
                peak_lift = peak_lift.max(pose.paw_lift[paw] - base.paw_lift[paw]);
                let dx = pose.leg_dx[paw] - base.leg_dx[paw];
                min_dx = min_dx.min(dx);
                max_dx = max_dx.max(dx);
            }
        }
        assert!(peak_lift > 8.5 && peak_lift <= 11.0);
        assert!(min_dx < 1.5 && max_dx > 5.0);
    }

    let mut nan_pose = Pose {
        paw_spread: f32::NAN,
        ..Pose::default()
    };
    let active = ActiveMicro {
        id: MicroId::PawShake,
        elapsed_ms: 200,
        variant: 0,
    };
    apply_micro(active, &mut nan_pose);
    assert!(nan_pose.paw_spread.is_finite());
}
