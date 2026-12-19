//! 微动作全集往返、规格门控、情绪调制与姿态边界回归测试。
//! 子模块导航：`EarFlatten`/`TailWrap`/`NoseLick` 姿态边界测试见 `stats_tests/micro/detail_poses.rs`。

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

mod detail_poses;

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
    while now < 600_000 {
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
        (27, id, exp.idx)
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
    assert_eq!(MicroId::ALL.len(), 27);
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
        MicroId::WhiskerSplay,
        MicroId::ChirpChatter,
        MicroId::CheekRub,
        MicroId::TailTipFlick,
        MicroId::EarSwivel,
        MicroId::PawTuckShift,
        MicroId::ChinStretch,
        MicroId::NoseTwitch,
        MicroId::ShoulderRoll,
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
