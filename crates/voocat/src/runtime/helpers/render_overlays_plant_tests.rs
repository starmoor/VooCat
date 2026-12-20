//! 桌面小花盆实时渲染叠层接线离线单测（覆盖五阶成长映射、浇水脉动、微风相位、勿扰/遮盖门控与非有限值保护）。

use super::*;

fn test_world(seed: u64) -> World {
    World::new(
        Point::new(0, 0),
        Point::new(192, 288),
        Rect::new(0, 0, 1280, 800),
        seed,
    )
}

#[test]
fn desk_plant_overlay_guards_inactive_non_finite_and_clamps_offsets() {
    let snap = |active, stage, offset, sway, pulse| PlantSnapshot {
        active,
        stage,
        waterings: 3,
        sway_phase: sway,
        anchor_offset_px: offset,
        watered_pulse: pulse,
    };

    assert!(
        desk_plant_overlay_from_snapshot(snap(false, PlantStage::Leafy, (-44.0, 0.0), 0.2, 0.5))
            .is_none()
    );
    assert!(
        desk_plant_overlay_from_snapshot(snap(true, PlantStage::Leafy, (f32::NAN, 0.0), 0.2, 0.5))
            .is_none()
    );
    assert!(
        desk_plant_overlay_from_snapshot(snap(
            true,
            PlantStage::Leafy,
            (-44.0, f32::INFINITY),
            0.2,
            0.5
        ))
        .is_none()
    );
    assert!(
        desk_plant_overlay_from_snapshot(snap(
            true,
            PlantStage::Leafy,
            (-44.0, 0.0),
            f32::NAN,
            0.5
        ))
        .is_none()
    );
    assert!(
        desk_plant_overlay_from_snapshot(snap(
            true,
            PlantStage::Leafy,
            (-44.0, 0.0),
            0.2,
            f32::NEG_INFINITY
        ))
        .is_none()
    );

    let clamped = desk_plant_overlay_from_snapshot(snap(
        true,
        PlantStage::Blooming,
        (-200.0, 90.0),
        1.25,
        1.8,
    ))
    .unwrap();
    assert_eq!(clamped.stage, scene::DeskPlantVisualStage::Blooming);
    assert_eq!(clamped.offset_px, (-62.0, 12.0));
    assert!((clamped.sway_phase - 0.25).abs() < 1e-5);
    assert!((clamped.watered_pulse - 1.0).abs() < 1e-5);
}

#[test]
fn desk_plant_overlay_wires_all_five_stages_watering_pulse_and_dnd_guards() {
    let idle_rig = RigPose::from_pose(&Pose::default());
    let mut world = test_world(71);
    let mut now = MonoMs(5_000);
    world.handle(Event::Tick { now });
    assert!(desk_plant_overlay_from_world(&world).is_none());
    assert!(extended_activity_overlay_from_world(&world, &idle_rig, now, 1.0).is_none());

    // 1. 摆出小花盆 -> 幼苗态
    world.handle(Event::TogglePlant { enable: Some(true) });
    let s0 = extended_activity_overlay_from_world(&world, &idle_rig, now, 1.0)
        .unwrap()
        .desk_plant
        .unwrap();
    assert_eq!(s0.stage, scene::DeskPlantVisualStage::Seedling);
    assert_eq!(s0.watered_pulse, 0.0);

    // 2. 浇水 1 次 -> 抽芽态 + 浇水脉动拉满，推进时间后相位前进且脉动衰减
    world.handle(Event::WaterPlant);
    let s1 = desk_plant_overlay_from_world(&world).unwrap();
    assert_eq!(s1.stage, scene::DeskPlantVisualStage::Sprout);
    assert!(s1.watered_pulse > 0.9);
    now = MonoMs(now.0 + 900);
    world.handle(Event::Tick { now });
    let s1_mid = desk_plant_overlay_from_world(&world).unwrap();
    assert!(s1_mid.sway_phase > 0.0);
    assert!(s1_mid.watered_pulse > 0.1 && s1_mid.watered_pulse < 0.9);

    // 3. 连续浇水推进至 Leafy(3)、Budding(6)、Blooming(10)
    for _ in 0..2 {
        world.handle(Event::WaterPlant);
    }
    assert_eq!(
        desk_plant_overlay_from_world(&world).unwrap().stage,
        scene::DeskPlantVisualStage::Leafy
    );
    for _ in 0..3 {
        world.handle(Event::WaterPlant);
    }
    assert_eq!(
        desk_plant_overlay_from_world(&world).unwrap().stage,
        scene::DeskPlantVisualStage::Budding
    );
    for _ in 0..4 {
        world.handle(Event::WaterPlant);
    }
    assert_eq!(
        desk_plant_overlay_from_world(&world).unwrap().stage,
        scene::DeskPlantVisualStage::Blooming
    );

    // 4. 勿扰模式严格静默，关闭后恢复；收起后返回 None
    world.set_do_not_disturb(true);
    assert!(desk_plant_overlay_from_world(&world).is_none());
    world.set_do_not_disturb(false);
    assert!(desk_plant_overlay_from_world(&world).is_some());
    world.handle(Event::TogglePlant {
        enable: Some(false),
    });
    assert!(desk_plant_overlay_from_world(&world).is_none());
}
