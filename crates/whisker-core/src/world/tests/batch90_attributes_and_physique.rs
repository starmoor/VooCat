//! Batch 90 联合回归：验证 `World::physique`、`World::cat_attributes_snapshot` 与双层心情及 `affect_weights` 行为权重的协同一致性。

use crate::{
    affect::{Affect, AffectChannel},
    behavior::{AmbientAction, AmbientPoolDebug, Behavior, affect_weight_multiplier},
    geom::{Point, Rect},
    rig::{DEFAULT_WEIGHT, Physique},
    stats::{BodyCondition, DEFAULT_AGE_MONTHS, MoodTone, Needs},
    time::MonoMs,
    world::{DebugOverrides, DebugPatch, World},
};

const DEFAULT_MUSCLE: f32 = 35.0;

fn standard_world() -> World {
    let mut world = World::new(
        Point::new(200, 752),
        Point::new(192, 288),
        Rect::new(0, 0, 1920, 1040),
        7,
    );
    let patch = DebugPatch {
        needs: Needs {
            weight: DEFAULT_WEIGHT,
            muscle: DEFAULT_MUSCLE,
            ..Needs::default()
        },
        personality: world.personality(),
        age_months: DEFAULT_AGE_MONTHS,
        pos: None,
        overrides: world.debug_overrides(),
    };
    world.apply_debug_patch(patch);
    world
}

fn patch_body(world: &mut World, age_months: f32, body_fat: f32, muscle: f32) {
    let mut needs = world.needs();
    needs.weight = body_fat;
    needs.muscle = muscle;
    let patch = DebugPatch {
        needs,
        personality: world.personality(),
        age_months,
        pos: None,
        overrides: world.debug_overrides(),
    };
    world.apply_debug_patch(patch);
}

#[test]
fn default_adult_physique_is_identity_and_snapshot_matches_world_state() {
    let world = standard_world();
    let phys = world.physique();
    assert_eq!(phys, Physique::IDENTITY);
    assert!(phys.is_identity());

    let needs = world.needs();
    let snap = world.cat_attributes_snapshot();
    assert!((snap.satiety - (100.0 - needs.hunger)).abs() < 1e-5);
    assert!((snap.hydration - (100.0 - needs.thirst)).abs() < 1e-5);
    assert!((snap.energy - (100.0 - needs.fatigue)).abs() < 1e-5);
    assert!((snap.health - needs.health).abs() < 1e-5);
    assert!((snap.happiness - needs.happiness).abs() < 1e-5);
    assert_eq!(snap.mood_tone, MoodTone::Delighted);
    assert_eq!(snap.affect, Affect::default());
    assert_eq!(snap.affect_label, "平静");
    assert!((snap.body_fat - DEFAULT_WEIGHT).abs() < 1e-5);
    assert!((snap.muscle - DEFAULT_MUSCLE).abs() < 1e-5);
    assert!((snap.body_weight_kg - needs.body_weight_kg()).abs() < 1e-5);
    assert_eq!(snap.body_condition, BodyCondition::Balanced);
    assert!((snap.age_months - DEFAULT_AGE_MONTHS).abs() < 1e-5);
    assert!(snap.care_hint.contains("状态很棒"));
}

#[test]
fn body_fat_muscle_and_age_changes_evolve_physique_and_condition_in_sync() {
    let mut world = standard_world();

    // 1. 肌肉量从低到高单调演化，并触发 Balanced -> Athletic。
    patch_body(&mut world, 24.0, 30.0, 10.0);
    let low_m = world.physique();
    let low_snap = world.cat_attributes_snapshot();
    assert_eq!(low_snap.body_condition, BodyCondition::Balanced);
    assert!(low_m.limb_thickness < 1.0);
    assert!(low_m.shoulder_width < 1.0);
    assert_eq!(low_m.muscle_tone, 0.0);

    patch_body(&mut world, 24.0, 30.0, 75.0);
    let high_m = world.physique();
    let high_snap = world.cat_attributes_snapshot();
    assert_eq!(high_snap.body_condition, BodyCondition::Athletic);
    assert!(high_m.muscle_tone > 0.5);
    assert!(high_m.limb_thickness > 1.05);
    assert!(high_m.shoulder_width > 1.05);
    assert!(low_m.limb_thickness < high_m.limb_thickness);
    assert!(low_m.shoulder_width < high_m.shoulder_width);

    // 2. 体脂量单调演化：Lean -> Balanced -> Plump -> Chubby。
    patch_body(&mut world, 24.0, 10.0, DEFAULT_MUSCLE);
    let lean_p = world.physique();
    assert_eq!(
        world.cat_attributes_snapshot().body_condition,
        BodyCondition::Lean
    );

    patch_body(&mut world, 24.0, 30.0, DEFAULT_MUSCLE);
    let bal_p = world.physique();
    assert_eq!(
        world.cat_attributes_snapshot().body_condition,
        BodyCondition::Balanced
    );

    patch_body(&mut world, 24.0, 58.0, DEFAULT_MUSCLE);
    let plump_p = world.physique();
    assert_eq!(
        world.cat_attributes_snapshot().body_condition,
        BodyCondition::Plump
    );

    patch_body(&mut world, 24.0, 88.0, DEFAULT_MUSCLE);
    let chubby_p = world.physique();
    assert_eq!(
        world.cat_attributes_snapshot().body_condition,
        BodyCondition::Chubby
    );

    assert!(lean_p.torso_width < bal_p.torso_width);
    assert!(bal_p.torso_width < plump_p.torso_width);
    assert!(plump_p.torso_width < chubby_p.torso_width);
    assert!(lean_p.belly_plump < bal_p.belly_plump);
    assert!(bal_p.belly_plump < plump_p.belly_plump);
    assert!(plump_p.belly_plump < chubby_p.belly_plump);

    // 3. 月龄变化：幼猫头身比大、老年出现银霜。
    patch_body(&mut world, 3.0, DEFAULT_WEIGHT, DEFAULT_MUSCLE);
    let kitten = world.physique();
    assert!(kitten.body_scale < 0.92);
    assert!(kitten.head_scale > 1.05);
    assert_eq!(kitten.senior_silver, 0.0);

    patch_body(&mut world, 180.0, DEFAULT_WEIGHT, DEFAULT_MUSCLE);
    let senior = world.physique();
    assert!(senior.body_scale < 1.0);
    assert!(senior.senior_silver > 0.4);
}

#[test]
fn affect_impulses_stay_separate_from_mood_tone_and_modulate_behavior_weights() {
    let mut world = standard_world();
    let now = MonoMs(120_000);

    // 基准平静：所有情绪乘子均为 1.0。
    let calm_snap = world.cat_attributes_snapshot();
    assert_eq!(calm_snap.mood_tone, MoodTone::Delighted);
    assert_eq!(calm_snap.affect_label, "平静");
    assert_eq!(
        affect_weight_multiplier(calm_snap.affect, Behavior::Walk),
        1.0
    );
    assert_eq!(
        affect_weight_multiplier(calm_snap.affect, Behavior::Knead),
        1.0
    );

    // 注入强惊恐脉冲：长期心境仍为愉悦，但瞬时标签为惊恐，且抑制 Walk/Pounce、抬升 Peek/Groom。
    world.apply_affect_impulse(AffectChannel::Fear, 0.85);
    let fear_snap = world.cat_attributes_snapshot();
    assert_eq!(fear_snap.mood_tone, MoodTone::Delighted);
    assert_eq!(fear_snap.affect_label, "惊恐");
    assert!(affect_weight_multiplier(fear_snap.affect, Behavior::Walk) < 0.7);
    assert!(affect_weight_multiplier(fear_snap.affect, Behavior::Pounce) < 0.7);
    assert!(affect_weight_multiplier(fear_snap.affect, Behavior::Peek) > 1.3);
    assert!(affect_weight_multiplier(fear_snap.affect, Behavior::Groom) > 1.2);

    // 验证动态动作权重池开启时，ambient_pool_debug 同步感知情绪调制（惊恐下 Groom 占比高于平静态）。
    let mut dynamic_overrides = DebugOverrides {
        use_fixed_action_weights: false,
        ..world.debug_overrides()
    };
    let mut calm_world = standard_world();
    calm_world.apply_debug_patch(DebugPatch {
        needs: calm_world.needs(),
        personality: calm_world.personality(),
        age_months: DEFAULT_AGE_MONTHS,
        pos: None,
        overrides: dynamic_overrides,
    });
    calm_world.clear_action_cooldowns();
    let calm_pool = calm_world.ambient_pool_debug(now);

    world.apply_debug_patch(DebugPatch {
        needs: world.needs(),
        personality: world.personality(),
        age_months: DEFAULT_AGE_MONTHS,
        pos: None,
        overrides: dynamic_overrides,
    });
    world.clear_action_cooldowns();
    let fear_pool = world.ambient_pool_debug(now);
    let find_weight = |pool: &AmbientPoolDebug, a: AmbientAction| {
        pool.slots
            .iter()
            .find(|s| s.action == a)
            .map(|s| s.effective_weight)
            .unwrap_or(0.0)
    };
    assert!(
        find_weight(&fear_pool, AmbientAction::Groom)
            > find_weight(&calm_pool, AmbientAction::Groom)
    );
    assert!(
        find_weight(&fear_pool, AmbientAction::Yawn) < find_weight(&calm_pool, AmbientAction::Yawn)
    );

    // 注入强愤怒：与惊恐共存为「惊怒」，抑制 Nuzzle/Knead。
    world.apply_affect_impulse(AffectChannel::Anger, 0.80);
    let rage_snap = world.cat_attributes_snapshot();
    assert_eq!(rage_snap.mood_tone, MoodTone::Delighted);
    assert_eq!(rage_snap.affect_label, "惊怒");
    assert!(affect_weight_multiplier(rage_snap.affect, Behavior::Nuzzle) < 0.4);
    assert!(affect_weight_multiplier(rage_snap.affect, Behavior::Knead) < 0.4);

    // 慢变量健康/开心极低时，即使注入强 Joy 脉冲，长期心境仍为 Low，瞬时为开心且抬升 Knead/Nuzzle。
    dynamic_overrides.use_fixed_action_weights = true;
    world.apply_debug_patch(DebugPatch {
        needs: Needs {
            health: 28.0,
            happiness: 22.0,
            ..Needs::default()
        },
        personality: world.personality(),
        age_months: DEFAULT_AGE_MONTHS,
        pos: None,
        overrides: dynamic_overrides,
    });
    world.apply_affect_impulse(AffectChannel::Joy, 0.95);
    let low_joy_snap = world.cat_attributes_snapshot();
    assert_eq!(low_joy_snap.mood_tone, MoodTone::Low);
    assert_eq!(low_joy_snap.affect_label, "开心");
    assert!(affect_weight_multiplier(low_joy_snap.affect, Behavior::Knead) > 1.4);
    assert!(affect_weight_multiplier(low_joy_snap.affect, Behavior::Nuzzle) > 1.4);
}
