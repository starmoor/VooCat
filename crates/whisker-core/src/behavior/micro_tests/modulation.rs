//! 微动作挣扎与调制单调性测试：验证 `ScruffStruggle`、`DreamKick` 互斥及 `INV-A8` 边界。

use crate::{
    geom::{Point, Rect},
    perceive::Perception,
    pose::Pose,
    stats::{Needs, Personality},
    time::MonoMs,
};

use super::super::{
    ActionPayload, Behavior, BehaviorState, Context, micro::ActiveMicro, micro::MicroId, modulate,
};
use super::simulate_host;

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
            ..Personality::default()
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
        action_weights: super::super::ActionWeights::DEV_FIXED,
        use_fixed_action_weights: super::super::USE_FIXED_DEV_WEIGHTS,
        window_pass_mode: super::super::WindowPassMode::Block,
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
        ..Personality::default()
    };
    let docile = Personality {
        temperament: 15.0,
        affectionate: 95.0,
        curious: 40.0,
        ..Personality::default()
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
