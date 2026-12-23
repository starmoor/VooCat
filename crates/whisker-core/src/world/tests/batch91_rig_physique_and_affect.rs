//! Batch 91 联合回归：验证 `World::rig_pose` 实机接通肌肉量外形 `Physique` 与三元情绪 `Affect` 实时耳眼/瞳孔/炸毛调制及平静态零偏移。

use crate::{
    affect::AffectChannel,
    event::Event,
    geom::{Point, Rect},
    rig::{DEFAULT_WEIGHT, Physique, RigPose},
    stats::{DEFAULT_AGE_MONTHS, Needs},
    time::MonoMs,
    world::{DebugPatch, World},
};

const DEFAULT_MUSCLE: f32 = 35.0;

fn standard_world() -> World {
    let mut world = World::new(
        Point::new(200, 752),
        Point::new(192, 288),
        Rect::new(0, 0, 1920, 1040),
        7,
    );
    world.apply_debug_patch(DebugPatch {
        needs: Needs {
            weight: DEFAULT_WEIGHT,
            muscle: DEFAULT_MUSCLE,
            ..Needs::default()
        },
        personality: world.personality(),
        age_months: DEFAULT_AGE_MONTHS,
        pos: None,
        overrides: world.debug_overrides(),
    });
    world
}

#[test]
fn default_calm_adult_rig_pose_is_identity_and_has_zero_affect_offset() {
    let world = standard_world();
    let now = MonoMs(1_000);
    let rig = world.rig_pose(now);
    let raw_baseline = RigPose::from_pose(&world.pose(now));

    assert_eq!(rig.physique, Physique::IDENTITY);
    assert!(rig.physique.is_identity());
    assert_eq!(rig.ear_l, raw_baseline.ear_l);
    assert_eq!(rig.ear_r, raw_baseline.ear_r);
    assert_eq!(rig.brow_press, raw_baseline.brow_press);
    assert_eq!(rig.brow_tilt, raw_baseline.brow_tilt);
    assert_eq!(rig.lower_lid, raw_baseline.lower_lid);
    assert_eq!(rig.blush, raw_baseline.blush);
    assert_eq!(rig.pupil_scale, raw_baseline.pupil_scale);
    assert_eq!(rig.fur_puff, raw_baseline.fur_puff);
}

#[test]
fn rig_pose_physique_tracks_muscle_weight_and_age_changes_live() {
    let mut world = standard_world();
    let now = MonoMs(2_000);
    // 先步进一次，确保 current_rig 缓存命中路径也同步反映最新 physique。
    let _ = world.handle(Event::Tick { now });
    assert!(world.rig_pose(now).physique.is_identity());

    let mut patch = DebugPatch {
        needs: Needs {
            weight: 84.0,
            muscle: 88.0,
            ..Needs::default()
        },
        personality: world.personality(),
        age_months: 180.0,
        pos: None,
        overrides: world.debug_overrides(),
    };
    world.apply_debug_patch(patch);
    let updated = world.rig_pose(now);
    assert_eq!(updated.physique, world.physique());
    assert!(updated.physique.torso_width > 1.10);
    assert!(updated.physique.muscle_tone > 0.70);
    assert!(updated.physique.limb_thickness > 1.10);
    assert!(updated.physique.shoulder_width > 1.08);
    assert!(updated.physique.senior_silver > 0.40);

    patch.needs.weight = 8.0;
    patch.needs.muscle = 10.0;
    patch.age_months = 3.0;
    world.apply_debug_patch(patch);
    let kitten_lean = world.rig_pose(now);
    assert_eq!(kitten_lean.physique, world.physique());
    assert!(kitten_lean.physique.body_scale < 0.92);
    assert!(kitten_lean.physique.torso_width < 0.96);
    assert!(kitten_lean.physique.limb_thickness < 0.95);
    assert_eq!(kitten_lean.physique.muscle_tone, 0.0);
}

#[test]
fn rig_pose_modulates_ears_eyes_pupil_and_fur_on_affect_and_recovers_when_calm() {
    let now = MonoMs(4_000);
    let baseline_world = standard_world();
    let base = baseline_world.rig_pose(now);

    // 1. Joy：柔和耳倾、微眯笑眼、轻红晕。
    let mut joy_world = standard_world();
    joy_world.apply_affect_impulse(AffectChannel::Joy, 0.9);
    let joy_rig = joy_world.rig_pose(now);
    assert!(joy_rig.ear_l > base.ear_l);
    assert!(joy_rig.ear_r < base.ear_r);
    assert!(joy_rig.lower_lid > base.lower_lid);
    assert!(joy_rig.blush > base.blush);

    // 2. Fear：压耳、放大警惕瞳孔、轻炸毛、八字眉。
    let mut fear_world = standard_world();
    fear_world.apply_affect_impulse(AffectChannel::Fear, 0.9);
    let fear_rig = fear_world.rig_pose(now);
    assert!(fear_rig.ear_l < base.ear_l);
    assert!(fear_rig.ear_r > base.ear_r);
    assert!(fear_rig.pupil_scale > base.pupil_scale);
    assert!(fear_rig.fur_puff > base.fur_puff);
    assert!(fear_rig.brow_tilt < base.brow_tilt);

    // 3. Anger：压耳、倒八压眉、瞳孔收缩、轻炸毛。
    let mut anger_world = standard_world();
    anger_world.apply_affect_impulse(AffectChannel::Anger, 0.9);
    let anger_rig = anger_world.rig_pose(now);
    assert!(anger_rig.ear_l < base.ear_l);
    assert!(anger_rig.ear_r > base.ear_r);
    assert!(anger_rig.brow_press > base.brow_press);
    assert!(anger_rig.brow_tilt > base.brow_tilt);
    assert!(anger_rig.pupil_scale < base.pupil_scale);
    assert!(anger_rig.fur_puff > base.fur_puff);

    // 4. 经过长时间推进衰减回平静后，rig_pose 表情/耳朵完全恢复平静态零偏移。
    let mut decay_world = standard_world();
    let mut t = 1_000u64;
    let _ = decay_world.handle(Event::Tick { now: MonoMs(t) });
    decay_world.apply_affect_impulse(AffectChannel::Fear, 0.9);
    decay_world.apply_affect_impulse(AffectChannel::Anger, 0.8);
    for _ in 0..20 {
        t += 60_000;
        let _ = decay_world.handle(Event::Tick { now: MonoMs(t) });
    }
    let t_after = MonoMs(t);
    assert_eq!(decay_world.affect(), crate::affect::Affect::default());
    let recovered = decay_world.rig_pose(t_after);
    assert_eq!(recovered.fur_puff, 0.0);
    assert!((recovered.pupil_scale - 1.0).abs() < 1e-4);
}
