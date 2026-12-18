//! 微动作全集往返、规格门控、情绪调制与姿态边界回归测试。

use crate::{
    affect::Affect,
    behavior::{
        Behavior, MicroId,
        micro::{ActiveMicro, BlendMode, MICRO_COUNT, MicroContext, MicroGroup, MicroRunner},
        micro_poses::apply_micro,
        modulate,
        spec::{AmbientPolicy, ChannelMask},
        state::CooldownBook,
    },
    pose::Pose,
    stats::{Needs, Personality},
    time::MonoMs,
};

#[test]
fn micro_all_includes_slow_blink_and_paw_shake_with_roundtrip() {
    assert_eq!(MicroId::ALL.len(), 14);
    for (idx, id) in MicroId::ALL.iter().enumerate() {
        assert_eq!(id.index(), idx);
        assert_eq!(MicroId::parse(id.as_str()), Some(*id));
    }
    assert!(MicroId::ALL.contains(&MicroId::SlowBlink));
    assert!(MicroId::ALL.contains(&MicroId::PawShake));
    assert!(MicroId::ALL.contains(&MicroId::EarFlatten));

    let happy = Affect {
        joy: 0.8,
        fear: 0.0,
        anger: 0.0,
    };
    let tense = Affect {
        joy: 0.0,
        fear: 1.0,
        anger: 1.0,
    };
    for id in [MicroId::SlowBlink, MicroId::PawShake] {
        let f_happy = modulate::micro_affect_factor(happy, id);
        let f_tense = modulate::micro_affect_factor(tense, id);
        assert!(f_happy > 1.0 && f_happy <= 2.0, "{id:?} happy={f_happy}");
        assert!((0.35..1.0).contains(&f_tense), "{id:?} tense={f_tense}");
    }
}

#[test]
fn paw_shake_parse_spec_hosts_quiet_and_affect() {
    assert_eq!(MICRO_COUNT, 14);
    assert_eq!(MicroId::ALL[12], MicroId::PawShake);
    assert_eq!(MicroId::PawShake.index(), 12);
    assert_eq!(MicroId::PawShake.as_str(), "paw_shake");
    assert_eq!(MicroId::parse("paw_shake"), Some(MicroId::PawShake));
    assert_eq!(MicroId::parse("paw-shake"), Some(MicroId::PawShake));
    assert_eq!(MicroId::parse(" PAW_SHAKE "), Some(MicroId::PawShake));

    let spec = MicroId::PawShake.spec();
    assert_eq!(spec.group, MicroGroup::Detail);
    assert_eq!(spec.blend, BlendMode::Additive);
    assert!(spec.speech.is_none() && spec.allow_in_quiet);
    assert_eq!(spec.min_host_elapsed_ms, 1500);
    assert_eq!(spec.cooldown_ms, 15_000);
    assert!((spec.base_rate_per_sec - 0.04).abs() < 1e-6);
    assert_eq!(
        (
            spec.envelope.attack_ms,
            spec.envelope.hold_ms,
            spec.envelope.release_ms
        ),
        (100, 420, 160)
    );
    assert_eq!(
        spec.channels,
        ChannelMask::PAWS
            .union(ChannelMask::HEAD)
            .union(ChannelMask::BODY)
    );
    for h in [Behavior::Idle, Behavior::Watch, Behavior::Groom] {
        assert!(spec.hosts.contains(h));
    }
    for h in [Behavior::Walk, Behavior::Sleep, Behavior::Held] {
        assert!(!spec.hosts.contains(h));
    }

    let mut runner = MicroRunner::new(41);
    let mut cds = CooldownBook::new();
    let p = Personality::default();
    let n = Needs::default();
    let mut fires = 0u32;
    let mut now = 0u64;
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
        if runner.tick(&ctx, &mut cds).triggered_detail == Some(MicroId::PawShake) {
            fires += 1;
        }
    }
    assert!(fires >= 1, "安静模式下 PawShake 应允许正常触发");

    let calm = modulate::micro_affect_factor(Affect::default(), MicroId::PawShake);
    let joy = modulate::micro_affect_factor(
        Affect {
            joy: 0.9,
            ..Affect::default()
        },
        MicroId::PawShake,
    );
    let fear = modulate::micro_affect_factor(
        Affect {
            fear: 0.8,
            ..Affect::default()
        },
        MicroId::PawShake,
    );
    let anger = modulate::micro_affect_factor(
        Affect {
            anger: 0.8,
            ..Affect::default()
        },
        MicroId::PawShake,
    );
    assert_eq!(calm, 1.0);
    assert!(joy > 1.0 && joy <= 2.0, "joy={joy}");
    assert!((0.35..1.0).contains(&fear), "fear={fear}");
    assert!((0.35..1.0).contains(&anger), "anger={anger}");
}

#[test]
fn ear_flatten_parse_spec_quiet_affect_and_pose() {
    assert_eq!(MICRO_COUNT, 14);
    assert_eq!(MicroId::ALL[13], MicroId::EarFlatten);
    assert_eq!(MicroId::EarFlatten.index(), 13);
    assert_eq!(MicroId::EarFlatten.as_str(), "ear_flatten");
    for raw in ["ear_flatten", "ear-flatten", " EAR_FLATTEN "] {
        assert_eq!(MicroId::parse(raw), Some(MicroId::EarFlatten));
    }
    let spec = MicroId::EarFlatten.spec();
    assert_eq!(
        (spec.group, spec.blend),
        (MicroGroup::Detail, BlendMode::Additive)
    );
    assert!(spec.speech.is_none() && spec.allow_in_quiet);
    assert_eq!((spec.min_host_elapsed_ms, spec.cooldown_ms), (1000, 15_000));
    assert!((spec.base_rate_per_sec - 0.035).abs() < 1e-6);
    let e = spec.envelope;
    assert_eq!((e.attack_ms, e.hold_ms, e.release_ms), (140, 520, 260));
    let want_ch = ChannelMask::EARS
        .union(ChannelMask::HEAD)
        .union(ChannelMask::EYES);
    assert_eq!(spec.channels, want_ch);
    assert!(
        [Behavior::Idle, Behavior::Watch, Behavior::Walk]
            .into_iter()
            .all(|h| spec.hosts.contains(h))
    );
    assert!(
        [Behavior::Sleep, Behavior::Held, Behavior::Groom]
            .into_iter()
            .all(|h| !spec.hosts.contains(h))
    );

    let (mut runner, mut cds) = (MicroRunner::new(53), CooldownBook::new());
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
        if runner.tick(&ctx, &mut cds).triggered_detail == Some(MicroId::EarFlatten) {
            fires += 1;
        }
    }
    assert!(fires >= 1, "安静模式下 EarFlatten 应允许正常触发");

    let calm = modulate::micro_affect_factor(Affect::default(), MicroId::EarFlatten);
    let fear = modulate::micro_affect_factor(
        Affect {
            fear: 0.8,
            ..Affect::default()
        },
        MicroId::EarFlatten,
    );
    let anger = modulate::micro_affect_factor(
        Affect {
            anger: 0.8,
            ..Affect::default()
        },
        MicroId::EarFlatten,
    );
    let joy = modulate::micro_affect_factor(
        Affect {
            joy: 0.9,
            ..Affect::default()
        },
        MicroId::EarFlatten,
    );
    let max_tense = modulate::micro_affect_factor(
        Affect {
            fear: 1.0,
            anger: 1.0,
            joy: 0.0,
        },
        MicroId::EarFlatten,
    );
    assert_eq!(calm, 1.0);
    assert!(fear > calm && fear <= 2.0 && anger > calm && anger <= 2.0);
    assert!(max_tense <= 2.0 && max_tense >= fear && (0.35..calm).contains(&joy));

    let total = e.total_ms();
    for variant in 0..3u8 {
        let base = Pose {
            eye_open: 1.0,
            ..Pose::default()
        };
        for elapsed_ms in (0..=total).step_by(20).chain([u64::MAX]) {
            let mut pose = base;
            apply_micro(
                ActiveMicro {
                    id: MicroId::EarFlatten,
                    elapsed_ms,
                    variant,
                },
                &mut pose,
            );
            assert!(pose.ear_l.is_finite() && pose.ear_r.is_finite() && pose.head_dy.is_finite());
            assert!(pose.head_tilt.is_finite() && (0.0..=1.0).contains(&pose.eye_open));
            assert_eq!(
                (pose.paw_lift, pose.leg_lift, pose.body_tilt),
                (base.paw_lift, base.leg_lift, base.body_tilt)
            );
            let (dl, dr) = (pose.ear_l - base.ear_l, pose.ear_r - base.ear_r);
            if elapsed_ms == 0 || elapsed_ms >= total {
                assert_eq!((dl, dr, pose.head_dy - base.head_dy), (0.0, 0.0, 0.0));
                assert!((pose.eye_open - 1.0).abs() < 1e-6);
            } else if (140..660).contains(&elapsed_ms) {
                assert!(dl < -15.0 && dr > 15.0 && (dl + dr).abs() < 1e-4);
                assert!(
                    pose.head_dy > base.head_dy && pose.eye_open < 1.0 && pose.eye_open >= 0.77
                );
            }
        }
    }
    let mut squint = Pose {
        eye_open: 0.4,
        ..Pose::default()
    };
    apply_micro(
        ActiveMicro {
            id: MicroId::EarFlatten,
            elapsed_ms: 300,
            variant: 0,
        },
        &mut squint,
    );
    assert!((squint.eye_open - 0.4).abs() < 1e-6);
    let mut nan_p = Pose {
        ear_l: f32::NAN,
        ear_r: f32::INFINITY,
        head_dy: f32::NAN,
        head_tilt: f32::NEG_INFINITY,
        eye_open: f32::NAN,
        ..Pose::default()
    };
    apply_micro(
        ActiveMicro {
            id: MicroId::EarFlatten,
            elapsed_ms: 300,
            variant: 1,
        },
        &mut nan_p,
    );
    assert!(nan_p.ear_l.is_finite() && nan_p.ear_r.is_finite() && nan_p.head_dy.is_finite());
    assert!(nan_p.head_tilt.is_finite() && (0.0..=1.0).contains(&nan_p.eye_open));
}
