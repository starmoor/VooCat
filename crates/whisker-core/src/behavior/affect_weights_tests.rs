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
            !USE_FIXED_DEV_WEIGHTS,
            "Wave 3 已解锁真实生理与性格权重调制（USE_FIXED_DEV_WEIGHTS 须为 false）"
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

#[test]
fn mood_tone_matrix_and_combined_multiplier_cover_all_tones_and_channels() {
    use crate::behavior::affect_weights::{
        combined_mood_affect_multiplier, mood_tone_weight_multiplier,
    };
    use crate::stats::MoodTone;

    let tones = [
        MoodTone::Content,
        MoodTone::Delighted,
        MoodTone::Weary,
        MoodTone::Low,
    ];
    let affects = [
        Affect::default(),
        Affect {
            joy: 0.85,
            fear: 0.0,
            anger: 0.0,
        },
        Affect {
            joy: 0.0,
            fear: 0.85,
            anger: 0.0,
        },
        Affect {
            joy: 0.0,
            fear: 0.0,
            anger: 0.85,
        },
        Affect {
            joy: f32::NAN,
            fear: f32::INFINITY,
            anger: f32::NEG_INFINITY,
        },
    ];

    // 默认平静心境 + 平静瞬时情绪严格返回 1.0。
    for b in ALL_BEHAVIORS {
        assert_eq!(mood_tone_weight_multiplier(MoodTone::Content, b), 1.0);
        assert_eq!(
            combined_mood_affect_multiplier(MoodTone::Content, Affect::default(), b),
            1.0
        );
    }

    // Delighted 提高活跃/撒娇/玩耍权重；Weary/Low 提高休息/发呆并压低跳跃/奔跑。
    for b in [
        Behavior::Knead,
        Behavior::Nuzzle,
        Behavior::Pounce,
        Behavior::Jump,
    ] {
        assert!(mood_tone_weight_multiplier(MoodTone::Delighted, b) > 1.1);
    }
    for tone in [MoodTone::Weary, MoodTone::Low] {
        assert!(mood_tone_weight_multiplier(tone, Behavior::Sleep) > 1.25);
        assert!(mood_tone_weight_multiplier(tone, Behavior::Idle) > 1.2);
        assert!(mood_tone_weight_multiplier(tone, Behavior::Jump) < 0.65);
        assert!(mood_tone_weight_multiplier(tone, Behavior::Pounce) < 0.65);
        assert!(mood_tone_weight_multiplier(tone, Behavior::Walk) < 0.80);
    }

    // 4 种 MoodTone × 所有 Affect 样本 × 18 种行为全部有限且在安全区间内。
    for tone in tones {
        for affect in affects {
            for b in ALL_BEHAVIORS {
                let m = combined_mood_affect_multiplier(tone, affect, b);
                assert!(
                    m.is_finite() && (AFFECT_MULT_MIN..=AFFECT_MULT_MAX).contains(&m),
                    "tone={tone:?} affect={affect:?} behavior={b:?} 乘子异常：{m}"
                );
            }
        }
    }
}

#[test]
fn debug_set_and_clear_affect_roundtrip_without_touching_needs_or_snapshot() {
    use crate::stats::MoodTone;
    use crate::world::World;

    let mut world = World::new(
        Point::new(200, 752),
        Point::new(192, 288),
        Rect::new(0, 0, 1920, 1040),
        9,
    );
    let initial_needs = world.needs();
    let initial_snapshot = world.snapshot();

    world.debug_set_affect(0.9, 0.6, 0.2);
    // 冲突时 sanitized 优先保留负向通道并压缩 joy，且不改 Needs 与 Snapshot。
    assert_eq!(world.needs(), initial_needs);
    assert_eq!(world.snapshot(), initial_snapshot);
    let a = world.affect();
    assert!((a.fear - 0.6).abs() < 1e-5);
    assert!((a.anger - 0.2).abs() < 1e-5);
    assert!((a.joy - 0.4).abs() < 1e-5);
    assert_eq!(
        world.cat_attributes_snapshot().mood_tone,
        MoodTone::Delighted
    );

    // 非有限输入安全钳位。
    world.debug_set_affect(f32::NAN, f32::INFINITY, f32::NEG_INFINITY);
    assert_eq!(world.affect(), Affect::default());

    // 清除后恢复平静。
    world.debug_set_affect(0.0, 0.0, 0.85);
    assert_eq!(world.cat_attributes_snapshot().affect_label, "愤怒");
    world.debug_clear_affect();
    assert_eq!(world.affect(), Affect::default());
    assert_eq!(world.cat_attributes_snapshot().affect_label, "平静");
}
