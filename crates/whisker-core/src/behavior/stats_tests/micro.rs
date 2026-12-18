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

fn aff(joy: f32, fear: f32, anger: f32) -> Affect {
    Affect { joy, fear, anger }
}

fn apply(id: MicroId, elapsed_ms: u64, variant: u8, pose: &mut Pose) {
    apply_micro(
        ActiveMicro {
            id,
            elapsed_ms,
            variant,
        },
        pose,
    );
}

fn quiet_fires(seed: u64, target: MicroId) -> u32 {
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

struct DetailSpecExpect<'a> {
    idx: usize,
    key: &'a str,
    min_host_ms: u64,
    cooldown_ms: u64,
    rate: f32,
    env: (u32, u32, u32),
    channels: ChannelMask,
    allow: &'a [Behavior],
    forbid: &'a [Behavior],
    seed: u64,
}

fn assert_detail_spec(id: MicroId, exp: &DetailSpecExpect<'_>) -> u64 {
    assert_eq!(
        (MICRO_COUNT, MicroId::ALL[exp.idx], id.index()),
        (18, id, exp.idx)
    );
    assert_eq!(id.as_str(), exp.key);
    let hyphen = exp.key.replace('_', "-");
    let upper = format!(" {} ", exp.key.to_ascii_uppercase());
    for raw in [exp.key, hyphen.as_str(), upper.as_str()] {
        assert_eq!(MicroId::parse(raw), Some(id));
    }
    let spec = id.spec();
    assert_eq!(
        (spec.group, spec.blend),
        (MicroGroup::Detail, BlendMode::Additive)
    );
    assert!(spec.speech.is_none() && spec.allow_in_quiet);
    assert_eq!(
        (spec.min_host_elapsed_ms, spec.cooldown_ms),
        (exp.min_host_ms, exp.cooldown_ms)
    );
    assert!((spec.base_rate_per_sec - exp.rate).abs() < 1e-6);
    let e = spec.envelope;
    assert_eq!((e.attack_ms, e.hold_ms, e.release_ms), exp.env);
    assert_eq!(spec.channels, exp.channels);
    assert!(exp.allow.iter().all(|&h| spec.hosts.contains(h)));
    assert!(exp.forbid.iter().all(|&h| !spec.hosts.contains(h)));
    assert!(
        quiet_fires(exp.seed, id) >= 1,
        "安静模式下 {id:?} 应允许正常触发"
    );
    e.total_ms()
}

fn assert_positive_affect(id: MicroId) {
    let calm = modulate::micro_affect_factor(Affect::default(), id);
    let joy = modulate::micro_affect_factor(aff(0.9, 0.0, 0.0), id);
    let fear = modulate::micro_affect_factor(aff(0.0, 0.8, 0.0), id);
    let anger = modulate::micro_affect_factor(aff(0.0, 0.0, 0.8), id);
    assert_eq!(calm, 1.0);
    assert!(
        joy > calm && joy <= 2.0 && (0.35..calm).contains(&fear) && (0.35..calm).contains(&anger)
    );
}

#[test]
fn micro_all_includes_slow_blink_and_paw_shake_with_roundtrip() {
    assert_eq!(MicroId::ALL.len(), 18);
    for (idx, id) in MicroId::ALL.iter().enumerate() {
        assert_eq!(id.index(), idx);
        assert_eq!(MicroId::parse(id.as_str()), Some(*id));
    }
    for id in [
        MicroId::SlowBlink,
        MicroId::PawShake,
        MicroId::EarFlatten,
        MicroId::TailWrap,
        MicroId::NoseLick,
        MicroId::BackRipple,
        MicroId::LoafTuck,
    ] {
        assert!(MicroId::ALL.contains(&id));
    }
    let (happy, tense) = (aff(0.8, 0.0, 0.0), aff(0.0, 1.0, 1.0));
    for id in [MicroId::SlowBlink, MicroId::PawShake] {
        let f_happy = modulate::micro_affect_factor(happy, id);
        let f_tense = modulate::micro_affect_factor(tense, id);
        assert!(f_happy > 1.0 && f_happy <= 2.0, "{id:?} happy={f_happy}");
        assert!((0.35..1.0).contains(&f_tense), "{id:?} tense={f_tense}");
    }
}

#[test]
fn paw_shake_parse_spec_hosts_quiet_and_affect() {
    assert_detail_spec(
        MicroId::PawShake,
        &DetailSpecExpect {
            idx: 12,
            key: "paw_shake",
            min_host_ms: 1500,
            cooldown_ms: 15_000,
            rate: 0.04,
            env: (100, 420, 160),
            channels: ChannelMask::PAWS
                .union(ChannelMask::HEAD)
                .union(ChannelMask::BODY),
            allow: &[Behavior::Idle, Behavior::Watch, Behavior::Groom],
            forbid: &[Behavior::Walk, Behavior::Sleep, Behavior::Held],
            seed: 41,
        },
    );
    assert_positive_affect(MicroId::PawShake);
}

#[test]
fn ear_flatten_parse_spec_quiet_affect_and_pose() {
    let total = assert_detail_spec(
        MicroId::EarFlatten,
        &DetailSpecExpect {
            idx: 13,
            key: "ear_flatten",
            min_host_ms: 1000,
            cooldown_ms: 15_000,
            rate: 0.035,
            env: (140, 520, 260),
            channels: ChannelMask::EARS
                .union(ChannelMask::HEAD)
                .union(ChannelMask::EYES),
            allow: &[Behavior::Idle, Behavior::Watch, Behavior::Walk],
            forbid: &[Behavior::Sleep, Behavior::Held, Behavior::Groom],
            seed: 53,
        },
    );
    let calm = modulate::micro_affect_factor(Affect::default(), MicroId::EarFlatten);
    let fear = modulate::micro_affect_factor(aff(0.0, 0.8, 0.0), MicroId::EarFlatten);
    let anger = modulate::micro_affect_factor(aff(0.0, 0.0, 0.8), MicroId::EarFlatten);
    let joy = modulate::micro_affect_factor(aff(0.9, 0.0, 0.0), MicroId::EarFlatten);
    let max_tense = modulate::micro_affect_factor(aff(0.0, 1.0, 1.0), MicroId::EarFlatten);
    assert_eq!(calm, 1.0);
    assert!(fear > calm && fear <= 2.0 && anger > calm && anger <= 2.0);
    assert!(max_tense <= 2.0 && max_tense >= fear && (0.35..calm).contains(&joy));

    for variant in 0..3u8 {
        let base = Pose {
            eye_open: 1.0,
            ..Pose::default()
        };
        for elapsed_ms in (0..=total).step_by(20).chain([u64::MAX]) {
            let mut pose = base;
            apply(MicroId::EarFlatten, elapsed_ms, variant, &mut pose);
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
    apply(MicroId::EarFlatten, 300, 0, &mut squint);
    assert!((squint.eye_open - 0.4).abs() < 1e-6);
    let mut nan_p = Pose {
        ear_l: f32::NAN,
        ear_r: f32::INFINITY,
        head_dy: f32::NAN,
        head_tilt: f32::NEG_INFINITY,
        eye_open: f32::NAN,
        ..Pose::default()
    };
    apply(MicroId::EarFlatten, 300, 1, &mut nan_p);
    assert!(nan_p.ear_l.is_finite() && nan_p.ear_r.is_finite() && nan_p.head_dy.is_finite());
    assert!(nan_p.head_tilt.is_finite() && (0.0..=1.0).contains(&nan_p.eye_open));
}

#[test]
fn tail_wrap_parse_spec_hosts_quiet_affect_and_pose() {
    let total = assert_detail_spec(
        MicroId::TailWrap,
        &DetailSpecExpect {
            idx: 14,
            key: "tail_wrap",
            min_host_ms: 1500,
            cooldown_ms: 18_000,
            rate: 0.045,
            env: (260, 900, 280),
            channels: ChannelMask::TAIL
                .union(ChannelMask::BODY)
                .union(ChannelMask::HEAD)
                .union(ChannelMask::EARS),
            allow: &[Behavior::Idle, Behavior::Watch],
            forbid: &[
                Behavior::Walk,
                Behavior::Sleep,
                Behavior::Held,
                Behavior::Groom,
            ],
            seed: 67,
        },
    );
    assert_positive_affect(MicroId::TailWrap);

    for variant in 0..3u8 {
        let base = Pose {
            eye_open: 1.0,
            ..Pose::default()
        };
        for elapsed_ms in (0..=total).step_by(30).chain([u64::MAX]) {
            let mut pose = base;
            apply(MicroId::TailWrap, elapsed_ms, variant, &mut pose);
            assert!(
                pose.tail_lift.is_finite()
                    && pose.tail_wag.is_finite()
                    && pose.body_squash.is_finite()
                    && pose.spine_arch.is_finite()
                    && pose.ear_l.is_finite()
                    && pose.ear_r.is_finite()
                    && pose.head_dy.is_finite()
                    && pose.head_tilt.is_finite()
            );
            assert_eq!(
                (pose.paw_lift, pose.leg_lift, pose.eye_open),
                (base.paw_lift, base.leg_lift, base.eye_open)
            );
            if elapsed_ms == 0 || elapsed_ms >= total {
                assert_eq!(
                    (pose.tail_lift, pose.tail_wag),
                    (base.tail_lift, base.tail_wag)
                );
            } else if (260..1160).contains(&elapsed_ms) {
                assert!(pose.tail_lift < base.tail_lift && pose.tail_wag < base.tail_wag);
                assert!(pose.spine_arch > base.spine_arch && pose.body_squash < base.body_squash);
                if variant == 2 {
                    assert!(pose.head_dy > base.head_dy && pose.head_tilt > base.head_tilt);
                }
            }
        }
    }
    let mut nan_p = Pose {
        tail_lift: f32::NAN,
        tail_wag: f32::INFINITY,
        body_squash: f32::NAN,
        spine_arch: f32::NEG_INFINITY,
        ear_l: f32::NAN,
        ear_r: f32::INFINITY,
        head_dy: f32::NAN,
        head_tilt: f32::NAN,
        ..Pose::default()
    };
    apply(MicroId::TailWrap, 500, 2, &mut nan_p);
    assert!(
        nan_p.tail_lift.is_finite()
            && nan_p.tail_wag.is_finite()
            && nan_p.body_squash.is_finite()
            && nan_p.head_dy.is_finite()
    );
}

#[test]
fn nose_lick_parse_spec_hosts_quiet_affect_and_pose() {
    let total = assert_detail_spec(
        MicroId::NoseLick,
        &DetailSpecExpect {
            idx: 15,
            key: "nose_lick",
            min_host_ms: 1200,
            cooldown_ms: 14_000,
            rate: 0.04,
            env: (90, 260, 130),
            channels: ChannelMask::HEAD
                .union(ChannelMask::EYES)
                .union(ChannelMask::EARS),
            allow: &[Behavior::Idle, Behavior::Watch, Behavior::Groom],
            forbid: &[Behavior::Walk, Behavior::Sleep, Behavior::Held],
            seed: 79,
        },
    );
    assert!(
        MicroId::NoseLick
            .spec()
            .channels
            .intersects(MicroId::GroomPause.spec().channels)
    );
    assert_positive_affect(MicroId::NoseLick);

    for variant in 0..3u8 {
        let base = Pose {
            eye_open: 1.0,
            ..Pose::default()
        };
        let mut peak_tongue = 0.0f32;
        for elapsed_ms in (0..=total).step_by(20).chain([u64::MAX]) {
            let mut p = base;
            apply(MicroId::NoseLick, elapsed_ms, variant, &mut p);
            assert!(p.tongue_out.is_finite() && (0.0..=0.72).contains(&p.tongue_out));
            assert!(
                p.head_dy.is_finite()
                    && p.head_tilt.is_finite()
                    && p.ear_l.is_finite()
                    && p.ear_r.is_finite()
            );
            assert!((0.0..=1.0).contains(&p.eye_open) && p.paw_lift == base.paw_lift);
            if elapsed_ms == 0 || elapsed_ms >= total {
                assert_eq!((p.tongue_out, p.eye_open), (0.0, 1.0));
            } else if (90..350).contains(&elapsed_ms) {
                peak_tongue = peak_tongue.max(p.tongue_out);
                assert!(
                    p.eye_open < 1.0
                        && p.eye_open >= 0.77
                        && p.ear_l < base.ear_l
                        && p.ear_r > base.ear_r
                );
            }
        }
        assert!(
            peak_tongue > 0.40 && peak_tongue <= 0.65,
            "variant={variant} peak={peak_tongue}"
        );
    }
    let mut nan_p = Pose {
        tongue_out: f32::NAN,
        head_dy: f32::INFINITY,
        head_tilt: f32::NAN,
        ear_l: f32::NAN,
        ear_r: f32::NEG_INFINITY,
        eye_open: f32::NAN,
        ..Pose::default()
    };
    apply(MicroId::NoseLick, 200, 1, &mut nan_p);
    assert!(
        nan_p.tongue_out.is_finite()
            && nan_p.head_dy.is_finite()
            && nan_p.head_tilt.is_finite()
            && nan_p.ear_l.is_finite()
            && (0.0..=1.0).contains(&nan_p.eye_open)
    );
}
