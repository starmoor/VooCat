//! `ID-31` 三元情绪 `Affect` 行为权重与微动作调制单元测试。

use crate::{
    affect::Affect,
    behavior::{
        AFFECT_MULT_MAX, AFFECT_MULT_MIN, ActionWeights, AmbientAction, Behavior, BehaviorState,
        Context, MicroId, USE_FIXED_DEV_WEIGHTS, WindowPassMode, affect_weight_multiplier,
        modulate,
    },
    geom::{Point, Rect},
    perceive::Perception,
    stats::{Needs, Personality},
    terrain::{JumpEnvelope, MAX_JUMP_HOPS, TerrainMap},
    time::MonoMs,
};

const ALL_BEHAVIORS: [Behavior; 18] = [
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
    Behavior::Jump,
    Behavior::Peek,
    Behavior::Knead,
];

#[test]
fn calm_affect_returns_strictly_one_for_all_behaviors_and_micros() {
    const {
        assert!(
            USE_FIXED_DEV_WEIGHTS,
            "红线：开发期固定权重开关必须保持 true"
        );
    }
    let calm = Affect::default();
    for b in ALL_BEHAVIORS {
        assert_eq!(
            affect_weight_multiplier(calm, b),
            1.0,
            "平静态对 {b:?} 乘子必须严格为 1.0"
        );
    }
    for id in MicroId::ALL {
        assert_eq!(
            modulate::micro_affect_factor(calm, id),
            1.0,
            "平静态对微动作 {id:?} 乘子必须严格为 1.0"
        );
    }
}

#[test]
fn high_joy_boosts_affectionate_and_playful_behaviors_within_cap() {
    let joy = Affect {
        joy: 0.9,
        fear: 0.0,
        anger: 0.0,
    };
    for b in [
        Behavior::Knead,
        Behavior::Nuzzle,
        Behavior::Pounce,
        Behavior::Stretch,
    ] {
        let m = affect_weight_multiplier(joy, b);
        assert!(
            m > 1.0 && m <= 1.85,
            "高 joy 对 {b:?} 乘子={m} 应在 (1.0, 1.85]"
        );
    }
    assert!(
        affect_weight_multiplier(joy, Behavior::Knead)
            > affect_weight_multiplier(joy, Behavior::Idle),
        "高 joy 应提升 Knead 相对权重"
    );
    assert!(
        affect_weight_multiplier(joy, Behavior::Nuzzle)
            > affect_weight_multiplier(joy, Behavior::Idle),
        "高 joy 应提升 Nuzzle 相对权重"
    );
    assert!(modulate::micro_affect_factor(joy, MicroId::HeadTilt) > 1.0);
}

#[test]
fn high_fear_suppresses_open_roaming_and_boosts_peek_and_groom() {
    let fear = Affect {
        joy: 0.0,
        fear: 1.0,
        anger: 0.0,
    };
    for b in [Behavior::Walk, Behavior::Pounce, Behavior::ChaseCursor] {
        let m = affect_weight_multiplier(fear, b);
        assert!(
            (0.30..1.0).contains(&m),
            "高 fear 对 {b:?} 乘子={m} 应在 [0.30, 1.0)"
        );
    }
    assert!(affect_weight_multiplier(fear, Behavior::Peek) > 1.4);
    assert!(affect_weight_multiplier(fear, Behavior::Groom) > 1.3);
    assert!(modulate::micro_affect_factor(fear, MicroId::EarTwitch) > 1.4);
}

#[test]
fn high_anger_suppresses_affection_and_raises_independent_actions() {
    let anger = Affect {
        joy: 0.0,
        fear: 0.0,
        anger: 1.0,
    };
    for b in [Behavior::Nuzzle, Behavior::Knead] {
        let m = affect_weight_multiplier(anger, b);
        assert!(
            (0.25..0.5).contains(&m),
            "高 anger 对 {b:?} 乘子={m} 应在 [0.25, 0.5)"
        );
    }
    for b in [Behavior::Walk, Behavior::Stretch, Behavior::Idle] {
        let m = affect_weight_multiplier(anger, b);
        assert!(
            m > 1.1 && m <= AFFECT_MULT_MAX,
            "高 anger 应适度提升 {b:?}，实得 {m}"
        );
    }
}

#[test]
fn all_bounds_and_non_finite_inputs_stay_finite_and_in_range() {
    let samples = [
        Affect::default(),
        Affect {
            joy: 1.0,
            fear: 0.0,
            anger: 0.0,
        },
        Affect {
            joy: 0.0,
            fear: 1.0,
            anger: 0.0,
        },
        Affect {
            joy: 0.0,
            fear: 0.0,
            anger: 1.0,
        },
        Affect {
            joy: 0.0,
            fear: 1.0,
            anger: 1.0,
        },
        Affect {
            joy: 0.5,
            fear: 0.5,
            anger: 0.5,
        },
        Affect {
            joy: f32::NAN,
            fear: f32::INFINITY,
            anger: f32::NEG_INFINITY,
        },
        Affect {
            joy: -10.0,
            fear: 99.0,
            anger: -0.5,
        },
    ];
    for a in samples {
        for b in ALL_BEHAVIORS {
            let m = affect_weight_multiplier(a, b);
            assert!(
                m.is_finite() && (AFFECT_MULT_MIN..=AFFECT_MULT_MAX).contains(&m),
                "affect={a:?} behavior={b:?} 乘子越界或非有限：{m}"
            );
        }
        for id in MicroId::ALL {
            let m = modulate::micro_affect_factor(a, id);
            assert!(
                m.is_finite() && (0.35..=2.0).contains(&m),
                "affect={a:?} micro={id:?} 乘子越界或非有限：{m}"
            );
        }
    }
}

#[test]
fn ambient_pool_status_reflects_affect_multiplier_and_keeps_calm_unchanged() {
    let work = Rect::new(0, 0, 1280, 720);
    let win = Rect::new(200, 480, 220, 240);
    let terrain = TerrainMap::new(0, work, win, 1.0);
    let perception = Perception::default();
    let mut state = BehaviorState::new(Point::new(200, 480), 42);
    state.force_wander_due();

    let make_ctx = |affect: Affect| Context {
        perception: &perception,
        needs: Needs::default(),
        personality: Personality::default(),
        age_months: 6.0,
        window: win,
        work,
        scale: 1.0,
        peers: &[],
        terrain: &terrain,
        support: Some(terrain.work_floor().id),
        window_terrain: false,
        do_not_disturb: false,
        dnd_span: None,
        jump_envelope: JumpEnvelope::DEV_FIXED,
        max_jump_hops: MAX_JUMP_HOPS,
        action_weights: ActionWeights::DEV_FIXED,
        use_fixed_action_weights: true,
        window_pass_mode: WindowPassMode::default(),
        allow_pass_without_exit: true,
        affect,
    };

    let calm_pool = state.ambient_pool_status(MonoMs(10_000), &make_ctx(Affect::default()));
    let fear_pool = state.ambient_pool_status(
        MonoMs(10_000),
        &make_ctx(Affect {
            joy: 0.0,
            fear: 0.9,
            anger: 0.0,
        }),
    );
    let slot = |pool: &crate::behavior::AmbientPoolDebug, a: AmbientAction| {
        pool.slots
            .iter()
            .find(|s| s.action == a)
            .unwrap()
            .effective_weight
    };
    assert!((slot(&calm_pool, AmbientAction::Walk) - ActionWeights::DEV_FIXED.walk).abs() < 1e-5);
    assert!(slot(&fear_pool, AmbientAction::Walk) < slot(&calm_pool, AmbientAction::Walk));
    assert!(slot(&fear_pool, AmbientAction::Groom) > slot(&calm_pool, AmbientAction::Groom));
}
