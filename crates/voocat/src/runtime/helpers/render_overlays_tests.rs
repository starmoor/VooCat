//! 运行时场景只读叠层映射辅助的离线单元测试（覆盖激光、毛线球、氛围、微天气、晒太阳、抓板、肉垫爪印、暖绒猫窝与配饰）。
//! 子模块导航：水碗、外观风格、专注环、呼吸光环、静默门控与轻庆祝彩屑测试见 `render_overlays_tests_scene`。

use super::*;
use whisker_core::stage_prop::sample_interactive_prop;
use whisker_core::world::{LaserDustFx, LaserPhase, LaserTrailPoint};

fn test_world(seed: u64) -> World {
    World::new(
        Point::new(0, 0),
        Point::new(192, 288),
        Rect::new(0, 0, 1280, 800),
        seed,
    )
}

fn empty_laser() -> LaserVisualState {
    LaserVisualState {
        active: false,
        phase: LaserPhase::Inactive,
        dot: None,
        trail: Vec::new(),
        landing_dust: None,
        pounce_count: 0,
        hit_count: 0,
        miss_count: 0,
        stamina: 0.0,
        last_pounce_hit: None,
    }
}

fn paw_state(
    active: bool,
    progress: f32,
    facing_left: bool,
    warm_pink: bool,
) -> PawprintsVisualState {
    PawprintsVisualState {
        active,
        progress,
        facing_left,
        warm_pink,
    }
}

fn nest_status(placed: bool, anchor_x: i32, occupied: bool, cozy_progress: f32) -> NestStatus {
    NestStatus {
        placed,
        anchor_x,
        occupied,
        cozy_progress,
    }
}

#[test]
fn laser_and_yarn_overlays_map_dpi_coordinates_and_cull_offscreen() {
    let win = Point::new(200, 100);
    assert!(laser_overlay_from_world(&empty_laser(), win, 2.0).is_none());
    let cat_y = 50.0 + CAT_TOP + 60.0;
    let vis = LaserVisualState {
        active: true,
        phase: LaserPhase::Stalk,
        dot: Some((220.0, cat_y)),
        trail: vec![LaserTrailPoint {
            x: 190.0,
            y: cat_y + 12.0,
            alpha: 0.8,
        }],
        landing_dust: Some(LaserDustFx {
            x: 196.0,
            y: 50.0 + CAT_TOP + 148.0,
            decay: 0.25,
            impact: 0.85,
            hit: true,
        }),
        ..empty_laser()
    };
    let ov = laser_overlay_from_world(&vis, win, 2.0).unwrap();
    assert!(ov.dot.is_none(), "实机激光红点已退场，仅保留扑击尘土");
    let dust = ov.dust.unwrap();
    assert!(
        (dust.center.0 - 96.0).abs() < 1e-4 && (dust.center.1 - (CAT_TOP + 148.0)).abs() < 1e-4
    );
    let dot_only = LaserVisualState {
        active: true,
        phase: LaserPhase::Stalk,
        dot: Some((220.0, cat_y)),
        ..empty_laser()
    };
    assert!(laser_overlay_from_world(&dot_only, win, 2.0).is_none());
    let yarn = YarnVisualState {
        x: 240.0,
        y: 50.0 + CAT_TOP + 135.0,
        vx: 320.0,
        spin_rad: 1.5,
        bounce_height: 4.0,
        bounce_squash: 0.3,
        active: true,
        bat_count: 1,
        bounce_count: 0,
    };
    let y_ov = yarn_overlay_from_world(&yarn, win, 2.0).unwrap();
    assert!(
        (y_ov.style.center.0 - 140.0).abs() < 1e-4 && (y_ov.style.velocity_x - 0.5).abs() < 1e-4
    );
    // 2x DPI 边缘越界时夹紧到窗口安全区，避免被意外裁切
    let edge_yarn = YarnVisualState {
        x: 520.0,
        y: 50.0 + CAT_TOP + 280.0,
        ..yarn
    };
    let clamped = yarn_overlay_from_world(&edge_yarn, win, 2.0).unwrap();
    assert_eq!(clamped.style.center, (YARN_SAFE_X.1, YARN_SAFE_Y.1));
    assert!(
        yarn_overlay_from_world(
            &YarnVisualState {
                active: false,
                ..yarn
            },
            win,
            2.0
        )
        .is_none()
    );
}

#[test]
fn ambient_and_weather_overlays_map_all_kinds_and_guard_silent() {
    for (kind, exp) in [
        (AmbientMoodKind::SleepZzz, AmbientKind::SleepZzz),
        (AmbientMoodKind::HappyHearts, AmbientKind::HappyHearts),
    ] {
        let st = AmbientMoodState {
            kind,
            intensity: 0.8,
            phase_sec: 1.5,
        };
        assert_eq!(ambient_overlay_from_state(st).unwrap().style.kind, exp);
    }
    for retired in [AmbientMoodKind::NightMoon, AmbientMoodKind::MorningGlow] {
        let st = AmbientMoodState {
            kind: retired,
            intensity: 0.8,
            phase_sec: 1.5,
        };
        assert!(ambient_overlay_from_state(st).is_none());
    }
    let bad_amb = AmbientMoodState {
        kind: AmbientMoodKind::SleepZzz,
        intensity: f32::NAN,
        phase_sec: 1.0,
    };
    assert!(ambient_overlay_from_state(bad_amb).is_none());
    for (kind, exp) in [
        (WeatherKind::Sunbeam, WeatherFxKind::Sunbeam),
        (WeatherKind::Rain, WeatherFxKind::Rain),
        (WeatherKind::Snow, WeatherFxKind::Snow),
        (WeatherKind::Leaves, WeatherFxKind::Leaves),
    ] {
        let st = WeatherVisualState {
            kind,
            intensity: 0.72,
            phase_secs: 2.3,
        };
        assert_eq!(weather_overlay_from_state(st).unwrap().style.kind, exp);
    }
    let clear = WeatherVisualState {
        kind: WeatherKind::Clear,
        intensity: 1.0,
        phase_secs: 1.0,
    };
    assert!(weather_overlay_from_state(clear).is_none());
}

#[test]
fn activity_overlay_wires_sunbath_scratch_pawprints_and_cozy_nest_with_guards() {
    for bad in [f32::NAN, f32::INFINITY, 0.0, -0.5] {
        assert!(sunbath_overlay_from_intensity(bad, MonoMs(1_000)).is_none());
    }
    for bad_paw in [
        paw_state(false, 0.3, false, true),
        paw_state(true, f32::NAN, false, true),
        paw_state(true, f32::INFINITY, false, true),
        paw_state(true, 1.0, true, false),
    ] {
        assert!(pawprints_overlay_from_state(bad_paw).is_none());
    }
    assert!(
        cozy_nest_overlay_from_status(
            nest_status(true, 0, true, f32::NAN),
            Point::new(0, 0),
            MonoMs(1_000),
            1.0
        )
        .is_none()
    );

    let idle_rig = RigPose::from_pose(&Pose::default());
    let mut world = test_world(13);
    assert!(extended_activity_overlay_from_world(&world, &idle_rig, MonoMs(1_000), 1.0).is_none());
    // 1. 晒太阳 + 勿扰门控
    world.handle(Event::Sunbath);
    let sun = extended_activity_overlay_from_world(&world, &idle_rig, MonoMs(1_200), 1.0).unwrap();
    assert!(
        sun.sunbath
            .is_some_and(|s| s.intensity > 0.1 && s.intensity <= 0.88)
    );
    world.set_do_not_disturb(true);
    assert!(extended_activity_overlay_from_world(&world, &idle_rig, MonoMs(1_300), 1.0).is_none());
    world.set_do_not_disturb(false);
    world.handle(Event::StopEnvAct);
    // 2. 猫抓板道具与朝左镜像
    let (mut scratch_pose, _) = sample_interactive_prop(PropKind::ScratchPost, 0.45);
    scratch_pose.flip = true;
    let sp = extended_activity_overlay_from_world(
        &world,
        &RigPose::from_pose(&scratch_pose),
        MonoMs(1_400),
        1.0,
    )
    .unwrap();
    assert_eq!(sp.scratch.unwrap().origin_pt.0, 50.0);
    // 3. 踩踩肉垫印 + 勿扰静默
    world.handle(Event::Pawprints);
    let paw = extended_activity_overlay_from_world(&world, &idle_rig, MonoMs(1_500), 1.0).unwrap();
    assert_eq!(
        paw.pawprints.unwrap().style.palette,
        PawprintPalette::WarmPink
    );
    world.set_do_not_disturb(true);
    assert!(extended_activity_overlay_from_world(&world, &idle_rig, MonoMs(1_600), 1.0).is_none());
    world.set_do_not_disturb(false);
    // 4. 桌面暖绒猫窝：空窝摆放 -> 入窝蜷睡 -> 离窝远距剔除 -> 收回
    world.handle(Event::PlaceNest(Some(world.pos.x)));
    assert!(
        !cozy_nest_overlay_from_world(&world, MonoMs(1_700), 1.0)
            .unwrap()
            .style
            .occupied
    );
    world.handle(Event::NapInNest);
    let occ = cozy_nest_overlay_from_world(&world, MonoMs(1_800), 1.0).unwrap();
    assert!(occ.style.occupied && occ.style.intensity >= 0.75);
    assert!(
        cozy_nest_overlay_from_status(
            nest_status(true, 600, false, 0.0),
            Point::new(0, 0),
            MonoMs(1_800),
            1.0
        )
        .is_none()
    );
    world.handle(Event::RemoveNest);
    assert!(cozy_nest_overlay_from_world(&world, MonoMs(1_900), 1.0).is_none());
}

#[test]
fn look_with_accessory_maps_valid_names_and_falls_back_safely() {
    use whisker_render::{AccessoryKind, AccessorySet};
    let base = Look::orange();
    for (name, kind) in [
        ("bowtie", AccessoryKind::Bowtie),
        ("scarf", AccessoryKind::Scarf),
        ("straw-hat", AccessoryKind::StrawHat),
        (" STAR_CLIP ", AccessoryKind::StarClip),
    ] {
        assert_eq!(
            look_with_accessory(&base, name).accessories,
            AccessorySet::from_single(kind)
        );
    }
    assert_eq!(
        look_with_accessory(&base, "straw-hat,scarf,glasses").accessories,
        AccessorySet::EMPTY
            .equip(AccessoryKind::Scarf)
            .equip(AccessoryKind::StrawHat)
            .equip(AccessoryKind::Glasses)
    );
    assert_eq!(
        look_with_accessory(&base, "none").accessories,
        AccessorySet::EMPTY
    );
    assert_eq!(
        look_with_accessory(&base, "unknown-hat").accessories,
        AccessorySet::EMPTY
    );
    let styled = look_with_accessory(&base, "straw-hat");
    assert_eq!((styled.fur, styled.pattern), (base.fur, base.pattern));
}

#[path = "render_overlays_tests_scene.rs"]
mod scene_tests;

#[path = "render_overlays_tests_wind_down.rs"]
mod wind_down_tests;

#[path = "render_overlays_tests_morning.rs"]
mod morning_tests;
