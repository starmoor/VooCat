//! 运行时场景晨光微光叠层测试子模块：覆盖 `dew_drop`、`morning_sun` 渲染、静默门控与全量叠层共存。

use super::super::render_overlays_scene::scene_overlays_from_world;
use super::*;
use whisker_render::cat::{
    CelebrationFxSpec, DewDropSpec, IdleTheaterKind, IdleTheaterSpec, MoodSparkKind, MoodSparkSpec,
    MorningSunSpec, NightLampSpec, RestCupSpec, RitualFxKind, RitualFxSpec, StretchArcSpec,
    WindDownGlowMode, WindDownGlowSpec,
};

#[test]
fn dew_drop_and_morning_sun_render_distinct_pixels_stay_silent_and_coexist() {
    let settings = crate::settings::AppSettings::default();
    let t0 = MonoMs(10_000);
    let mut world = test_world(871);

    // 默认空闲态保持 None（严格保证 80/80 快照 0-diff）
    let idle = scene_overlays_from_world(&world, t0, &settings);
    assert!(idle.dew_drop.is_none() && idle.morning_sun.is_none());

    // 免打扰 / PasswordFocus / RequestQuit 门控下保持 None
    world.set_do_not_disturb(true);
    let dnd = scene_overlays_from_world(&world, t0, &settings);
    assert!(dnd.dew_drop.is_none() && dnd.morning_sun.is_none());

    let mut pwd = test_world(872);
    pwd.handle(Event::PasswordFocus {
        focused: true,
        now: t0,
    });
    let pwd_ov = scene_overlays_from_world(&pwd, t0, &settings);
    assert!(pwd_ov.dew_drop.is_none() && pwd_ov.morning_sun.is_none());

    let mut dep = test_world(873);
    dep.handle(Event::RequestQuit {
        reason: "q".into(),
        now: t0,
    });
    let dep_ov = scene_overlays_from_world(&dep, t0, &settings);
    assert!(dep_ov.dew_drop.is_none() && dep_ov.morning_sun.is_none());

    let (rig, look) = (RigPose::from_pose(&Pose::default()), Look::orange());
    let draw = |overlays| {
        scene::render_rig_with_scene_overlays_ext(
            &rig,
            &look,
            None,
            None,
            None,
            2.0,
            &[],
            scene::ShadowStyle::Dark,
            None,
            None,
            None,
            None,
            None,
            None,
            scene::SceneStyle::default(),
            overlays,
        )
        .unwrap()
    };
    let assert_clean = |frame: &whisker_render::frame::Frame, label: &str| {
        assert!(!frame.diagnostics().is_clipped, "{label} 不得触边裁切");
        assert!(
            frame
                .rgba
                .chunks_exact(4)
                .all(|px| px[0] <= px[3] && px[1] <= px[3] && px[2] <= px[3]),
            "{label} 不得存在预乘 Alpha 越界"
        );
    };

    let base = draw(scene::SceneOverlays::default());
    let dew = draw(scene::SceneOverlays {
        dew_drop: Some(DewDropSpec::new(0.35)),
        ..Default::default()
    });
    let sun = draw(scene::SceneOverlays {
        morning_sun: Some(MorningSunSpec::new(0.35)),
        ..Default::default()
    });

    assert_clean(&dew.frame, "DewDrop");
    assert_clean(&sun.frame, "MorningSun");
    assert_ne!(
        base.frame.rgba, dew.frame.rgba,
        "DewDrop 应产生可见差异像素"
    );
    assert_ne!(
        base.frame.rgba, sun.frame.rgba,
        "MorningSun 应产生可见差异像素"
    );
    assert_ne!(
        dew.frame.rgba, sun.frame.rgba,
        "DewDrop 与 MorningSun 像素应显著区分"
    );

    // 与全量既有 SceneOverlays 共存时无裁切、无预乘 Alpha 越界
    let all = draw(scene::SceneOverlays {
        celebration: Some(CelebrationFxSpec::new(0.4, 7)),
        ritual_fx: Some(RitualFxSpec::new(RitualFxKind::BathShake, 0.5)),
        idle_theater: Some(IdleTheaterSpec::new(IdleTheaterKind::TinyBug, 0.3)),
        focus_guard: Some(scene::FocusGuardSpec::new(0.2)),
        mood_spark: Some(MoodSparkSpec::new(MoodSparkKind::Affection, 0.5)),
        wind_down_glow: Some(WindDownGlowSpec::new(WindDownGlowMode::Goodnight, 0.45)),
        night_lamp: Some(NightLampSpec::new(0.25)),
        rest_cup: Some(RestCupSpec::new(0.35)),
        stretch_arc: Some(StretchArcSpec::new(0.35)),
        dew_drop: Some(DewDropSpec::new(0.35)),
        morning_sun: Some(MorningSunSpec::new(0.35)),
        ..Default::default()
    });
    assert_clean(&all.frame, "AllWithDewDropAndMorningSun");
    assert_ne!(base.frame.rgba, all.frame.rgba);
}

#[test]
fn morning_cue_maps_lifecycle_mutual_exclusion_gates_and_renders_nonzero_pixels() {
    use super::super::render_overlays_scene::scene_overlays_with_morning_and_all_cues_from_world;
    use whisker_core::world::{
        CelebrationCueState, MORNING_CUE_DURATION_MS, MoodSparkCueState, MorningCueKind,
        MorningCueState, RestCueState,
    };

    let settings = crate::settings::AppSettings::default();
    let t0 = MonoMs(10_000);
    let world = test_world(880);
    let cel_state = CelebrationCueState::new();
    let spark_state = MoodSparkCueState::new();
    let rest_state = RestCueState::new();
    let mut morning_state = MorningCueState::new();

    // 默认空闲态为 None
    let idle = scene_overlays_with_morning_and_all_cues_from_world(
        &world,
        t0,
        &settings,
        &cel_state,
        &spark_state,
        &rest_state,
        &morning_state,
    );
    assert!(idle.dew_drop.is_none() && idle.morning_sun.is_none());

    let (rig, look) = (RigPose::from_pose(&Pose::default()), Look::orange());
    let draw = |overlays| {
        scene::render_rig_with_scene_overlays_ext(
            &rig,
            &look,
            None,
            None,
            None,
            2.0,
            &[],
            scene::ShadowStyle::Dark,
            None,
            None,
            None,
            None,
            None,
            None,
            scene::SceneStyle::default(),
            overlays,
        )
        .unwrap()
    };
    let base = draw(scene::SceneOverlays::default());

    // 1. MorningSun 触发并推进 -> Some(morning_sun) 且 dew_drop 为 None，渲染非零差异像素
    assert!(world.trigger_morning_cue(&mut morning_state, MorningCueKind::MorningSun));
    world.tick_morning_cue(&mut morning_state, 600);
    let sun_ov = scene_overlays_with_morning_and_all_cues_from_world(
        &world,
        t0,
        &settings,
        &cel_state,
        &spark_state,
        &rest_state,
        &morning_state,
    );
    assert!(sun_ov.morning_sun.is_some_and(|s| s.intensity > 0.5));
    assert!(sun_ov.dew_drop.is_none());
    let sun_frame = draw(sun_ov).frame;
    assert_ne!(base.frame.rgba, sun_frame.rgba);
    assert!(!sun_frame.diagnostics().is_clipped);

    // 2. 满 3_000ms 自动回落 None
    world.tick_morning_cue(&mut morning_state, MORNING_CUE_DURATION_MS);
    let after_sun = scene_overlays_with_morning_and_all_cues_from_world(
        &world,
        t0,
        &settings,
        &cel_state,
        &spark_state,
        &rest_state,
        &morning_state,
    );
    assert!(after_sun.dew_drop.is_none() && after_sun.morning_sun.is_none());

    // 3. DewDrop 触发并推进 -> Some(dew_drop) 且 morning_sun 为 None，渲染非零差异像素
    assert!(world.trigger_morning_cue(&mut morning_state, MorningCueKind::DewDrop));
    world.tick_morning_cue(&mut morning_state, 600);
    let dew_ov = scene_overlays_with_morning_and_all_cues_from_world(
        &world,
        t0,
        &settings,
        &cel_state,
        &spark_state,
        &rest_state,
        &morning_state,
    );
    assert!(dew_ov.morning_sun.is_none());
    assert!(dew_ov.dew_drop.is_some_and(|d| d.intensity > 0.5));
    let dew_frame = draw(dew_ov).frame;
    assert_ne!(base.frame.rgba, dew_frame.rgba);
    assert_ne!(sun_frame.rgba, dew_frame.rgba);
    assert!(!dew_frame.diagnostics().is_clipped);

    world.tick_morning_cue(&mut morning_state, MORNING_CUE_DURATION_MS);
    let after_dew = scene_overlays_with_morning_and_all_cues_from_world(
        &world,
        t0,
        &settings,
        &cel_state,
        &spark_state,
        &rest_state,
        &morning_state,
    );
    assert!(after_dew.dew_drop.is_none() && after_dew.morning_sun.is_none());

    // 4. 免打扰 / PasswordFocus / DragHeld / RequestQuit 四种门控下必须返回 None
    for gate in 0..4 {
        let mut gw = test_world(880 + gate);
        let gc = CelebrationCueState::new();
        let gs = MoodSparkCueState::new();
        let gr = RestCueState::new();
        let mut gm = MorningCueState::new();
        assert!(gw.trigger_morning_cue(&mut gm, MorningCueKind::MorningSun));
        gw.tick_morning_cue(&mut gm, 500);
        match gate {
            0 => {
                gw.set_do_not_disturb(true);
            }
            1 => {
                gw.handle(Event::PasswordFocus {
                    focused: true,
                    now: t0,
                });
            }
            2 => {
                gw.handle(Event::DragStart {
                    pos: Point::new(50, 50),
                });
            }
            _ => {
                gw.handle(Event::RequestQuit {
                    reason: "q".into(),
                    now: t0,
                });
            }
        }
        let ov = scene_overlays_with_morning_and_all_cues_from_world(
            &gw, t0, &settings, &gc, &gs, &gr, &gm,
        );
        assert!(
            ov.dew_drop.is_none() && ov.morning_sun.is_none(),
            "gate={gate} 命中时必须隐藏晨间问候微光"
        );
    }
}
