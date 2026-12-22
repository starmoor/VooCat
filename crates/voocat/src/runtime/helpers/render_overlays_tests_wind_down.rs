//! 运行时场景午间小憩与晚安仪式叠层测试子模块：覆盖 `wind_down_glow`、`night_lamp` 渲染、静默门控与多叠层共存。

use super::super::render_overlays_scene::scene_overlays_from_world;
use super::*;
use whisker_render::cat::{
    CelebrationFxSpec, IdleTheaterKind, IdleTheaterSpec, MoodSparkKind, MoodSparkSpec,
    NightLampSpec, RitualFxKind, RitualFxSpec, WindDownGlowMode, WindDownGlowSpec,
};

#[test]
fn wind_down_glow_and_night_lamp_render_distinct_pixels_stay_silent_and_coexist() {
    let settings = crate::settings::AppSettings::default();
    let t0 = MonoMs(10_000);
    let mut world = test_world(81);

    // 默认空闲态保持 None（严格保证 80/80 快照 0-diff）
    let idle = scene_overlays_from_world(&world, t0, &settings);
    assert!(idle.wind_down_glow.is_none() && idle.night_lamp.is_none());

    // 免打扰 / 密码焦点 / 离场门控下必须保持 None
    world.set_do_not_disturb(true);
    let dnd = scene_overlays_from_world(&world, t0, &settings);
    assert!(dnd.wind_down_glow.is_none() && dnd.night_lamp.is_none());

    let mut pwd = test_world(82);
    pwd.handle(Event::PasswordFocus {
        focused: true,
        now: t0,
    });
    let pwd_ov = scene_overlays_from_world(&pwd, t0, &settings);
    assert!(pwd_ov.wind_down_glow.is_none() && pwd_ov.night_lamp.is_none());

    let mut dep = test_world(83);
    dep.handle(Event::RequestQuit {
        reason: "q".into(),
        now: t0,
    });
    let dep_ov = scene_overlays_from_world(&dep, t0, &settings);
    assert!(dep_ov.wind_down_glow.is_none() && dep_ov.night_lamp.is_none());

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

    // Nap / Goodnight 柔光均绘制非零差异像素且彼此区分
    let nap = draw(scene::SceneOverlays {
        wind_down_glow: Some(WindDownGlowSpec::new(WindDownGlowMode::Nap, 0.45)),
        ..Default::default()
    });
    let goodnight = draw(scene::SceneOverlays {
        wind_down_glow: Some(WindDownGlowSpec::new(WindDownGlowMode::Goodnight, 0.45)),
        ..Default::default()
    });
    let lamp = draw(scene::SceneOverlays {
        night_lamp: Some(NightLampSpec::new(0.25)),
        ..Default::default()
    });

    assert_clean(&nap.frame, "Nap");
    assert_clean(&goodnight.frame, "Goodnight");
    assert_clean(&lamp.frame, "NightLamp");
    assert_ne!(base.frame.rgba, nap.frame.rgba, "Nap 应产生可见差异像素");
    assert_ne!(
        base.frame.rgba, goodnight.frame.rgba,
        "Goodnight 应产生可见差异像素"
    );
    assert_ne!(
        nap.frame.rgba, goodnight.frame.rgba,
        "Nap 与 Goodnight 像素应显著区分"
    );
    assert_ne!(
        base.frame.rgba, lamp.frame.rgba,
        "NightLamp 应产生可见差异像素"
    );

    // 与其余全部 SceneOverlays 共存时无裁切、无预乘 Alpha 越界
    let all = draw(scene::SceneOverlays {
        celebration: Some(CelebrationFxSpec::new(0.4, 7)),
        ritual_fx: Some(RitualFxSpec::new(RitualFxKind::BathShake, 0.5)),
        idle_theater: Some(IdleTheaterSpec::new(IdleTheaterKind::TinyBug, 0.3)),
        focus_guard: Some(scene::FocusGuardSpec::new(0.2)),
        mood_spark: Some(MoodSparkSpec::new(MoodSparkKind::Affection, 0.5)),
        wind_down_glow: Some(WindDownGlowSpec::new(WindDownGlowMode::Goodnight, 0.45)),
        night_lamp: Some(NightLampSpec::new(0.25)),
        ..Default::default()
    });
    assert_clean(&all.frame, "AllOverlaysCoexist");
    assert_ne!(base.frame.rgba, all.frame.rgba);
}

#[test]
fn wind_down_visual_snapshot_wires_idle_nap_goodnight_and_gates() {
    use whisker_core::world::{WindDownKind, WindDownStatus};
    let settings = crate::settings::AppSettings::default();
    let t0 = MonoMs(10_000);

    // 1. Idle / Counting 态均为 None
    let mut world = test_world(84);
    let idle_ov = scene_overlays_from_world(&world, t0, &settings);
    assert!(idle_ov.wind_down_glow.is_none() && idle_ov.night_lamp.is_none());

    let _ = world.start_wind_down(WindDownKind::Goodnight, Some(2_000), MonoMs(0));
    world.handle(Event::Tick { now: MonoMs(500) });
    assert!(matches!(
        world.wind_down_status(MonoMs(500)),
        WindDownStatus::Counting { .. }
    ));
    let counting_ov = scene_overlays_from_world(&world, MonoMs(500), &settings);
    assert!(counting_ov.wind_down_glow.is_none() && counting_ov.night_lamp.is_none());

    // 2. Nap Resting 返回 Some(Nap) 且 night_lamp 为 None
    let mut nap_world = test_world(85);
    let _ = nap_world.start_wind_down(WindDownKind::MiddayNap, Some(1_000), MonoMs(0));
    nap_world.handle(Event::Tick { now: MonoMs(1_500) });
    let nap_ov = scene_overlays_from_world(&nap_world, MonoMs(1_500), &settings);
    assert_eq!(
        nap_ov.wind_down_glow.map(|g| g.mode),
        Some(WindDownGlowMode::Nap)
    );
    assert!(nap_ov.wind_down_glow.is_some_and(|g| g.intensity > 0.0));
    assert!(nap_ov.night_lamp.is_none());

    // 3. Goodnight Resting 返回 Some(Goodnight) 与 Some(NightLamp) 且绘制非零差异像素
    let mut gn_world = test_world(86);
    let _ = gn_world.start_wind_down(WindDownKind::Goodnight, Some(1_000), MonoMs(0));
    gn_world.handle(Event::Tick { now: MonoMs(1_200) });
    let gn_ov = scene_overlays_from_world(&gn_world, MonoMs(1_200), &settings);
    assert_eq!(
        gn_ov.wind_down_glow.map(|g| g.mode),
        Some(WindDownGlowMode::Goodnight)
    );
    assert!(gn_ov.night_lamp.is_some_and(|l| l.intensity > 0.0));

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
    let gn_frame = draw(gn_ov).frame;
    assert_ne!(base.frame.rgba, gn_frame.rgba);
    assert!(!gn_frame.diagnostics().is_clipped);

    // 4. 免打扰 / PasswordFocus / DragHeld / RequestQuit 下必须返回 None
    for gate in 0..4 {
        let mut gw = test_world(840 + gate);
        let _ = gw.start_wind_down(WindDownKind::Goodnight, Some(1_000), MonoMs(0));
        gw.handle(Event::Tick { now: MonoMs(1_200) });
        assert!(
            scene_overlays_from_world(&gw, MonoMs(1_200), &settings)
                .wind_down_glow
                .is_some()
        );
        match gate {
            0 => {
                gw.set_do_not_disturb(true);
            }
            1 => {
                gw.handle(Event::PasswordFocus {
                    focused: true,
                    now: MonoMs(1_200),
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
                    now: MonoMs(1_200),
                });
            }
        }
        let ov = scene_overlays_from_world(&gw, MonoMs(1_200), &settings);
        assert!(
            ov.wind_down_glow.is_none() && ov.night_lamp.is_none(),
            "gate={gate} 命中时必须隐藏收尾仪式柔光与夜灯"
        );
    }
}

#[test]
fn rest_cup_and_stretch_arc_render_distinct_pixels_stay_silent_and_coexist() {
    use whisker_render::cat::{RestCupSpec, StretchArcSpec};
    let settings = crate::settings::AppSettings::default();
    let t0 = MonoMs(10_000);
    let mut world = test_world(87);

    // 默认空闲态保持 None（严守 80/80 快照 0-diff）
    let idle = scene_overlays_from_world(&world, t0, &settings);
    assert!(idle.rest_cup.is_none() && idle.stretch_arc.is_none());

    // 免打扰 / PasswordFocus / RequestQuit 门控下保持 None
    world.set_do_not_disturb(true);
    let dnd = scene_overlays_from_world(&world, t0, &settings);
    assert!(dnd.rest_cup.is_none() && dnd.stretch_arc.is_none());

    let mut pwd = test_world(88);
    pwd.handle(Event::PasswordFocus {
        focused: true,
        now: t0,
    });
    let pwd_ov = scene_overlays_from_world(&pwd, t0, &settings);
    assert!(pwd_ov.rest_cup.is_none() && pwd_ov.stretch_arc.is_none());

    let mut dep = test_world(89);
    dep.handle(Event::RequestQuit {
        reason: "q".into(),
        now: t0,
    });
    let dep_ov = scene_overlays_from_world(&dep, t0, &settings);
    assert!(dep_ov.rest_cup.is_none() && dep_ov.stretch_arc.is_none());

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
    let cup = draw(scene::SceneOverlays {
        rest_cup: Some(RestCupSpec::new(0.35)),
        ..Default::default()
    });
    let arc = draw(scene::SceneOverlays {
        stretch_arc: Some(StretchArcSpec::new(0.35)),
        ..Default::default()
    });
    assert_clean(&cup.frame, "RestCup");
    assert_clean(&arc.frame, "StretchArc");
    assert_ne!(
        base.frame.rgba, cup.frame.rgba,
        "RestCup 应产生可见差异像素"
    );
    assert_ne!(
        base.frame.rgba, arc.frame.rgba,
        "StretchArc 应产生可见差异像素"
    );
    assert_ne!(
        cup.frame.rgba, arc.frame.rgba,
        "RestCup 与 StretchArc 像素应显著区分"
    );

    // 与全量既有 SceneOverlays 共存无裁切、无预乘 Alpha 越界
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
        ..Default::default()
    });
    assert_clean(&all.frame, "AllWithRestCupAndStretchArc");
    assert_ne!(base.frame.rgba, all.frame.rgba);
}

#[test]
fn rest_cue_maps_lifecycle_mutual_exclusion_gates_and_renders_nonzero_pixels() {
    use super::super::render_overlays_scene::scene_overlays_with_all_cues_from_world;
    use whisker_core::world::{
        CelebrationCueState, MoodSparkCueState, REST_CUE_DURATION_MS, RestCueKind, RestCueState,
    };

    let settings = crate::settings::AppSettings::default();
    let t0 = MonoMs(10_000);
    let world = test_world(860);
    let cel_state = CelebrationCueState::new();
    let spark_state = MoodSparkCueState::new();
    let mut rest_state = RestCueState::new();

    // 默认空闲态为 None
    let idle = scene_overlays_with_all_cues_from_world(
        &world,
        t0,
        &settings,
        &cel_state,
        &spark_state,
        &rest_state,
    );
    assert!(idle.rest_cup.is_none() && idle.stretch_arc.is_none());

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

    // 1. WaterCup 触发并推进 -> Some(rest_cup) 且 stretch_arc 为 None，渲染非零差异像素
    assert!(world.trigger_rest_cue(&mut rest_state, RestCueKind::WaterCup));
    world.tick_rest_cue(&mut rest_state, 600);
    let cup_ov = scene_overlays_with_all_cues_from_world(
        &world,
        t0,
        &settings,
        &cel_state,
        &spark_state,
        &rest_state,
    );
    assert!(cup_ov.rest_cup.is_some_and(|c| c.intensity > 0.5));
    assert!(cup_ov.stretch_arc.is_none());
    let cup_frame = draw(cup_ov).frame;
    assert_ne!(base.frame.rgba, cup_frame.rgba);
    assert!(!cup_frame.diagnostics().is_clipped);

    // 2. 满 2_600ms 自动回落 None
    world.tick_rest_cue(&mut rest_state, REST_CUE_DURATION_MS);
    let after_cup = scene_overlays_with_all_cues_from_world(
        &world,
        t0,
        &settings,
        &cel_state,
        &spark_state,
        &rest_state,
    );
    assert!(after_cup.rest_cup.is_none() && after_cup.stretch_arc.is_none());

    // 3. StretchArc 触发并推进 -> Some(stretch_arc) 且 rest_cup 为 None，渲染非零差异像素
    assert!(world.trigger_rest_cue(&mut rest_state, RestCueKind::StretchArc));
    world.tick_rest_cue(&mut rest_state, 600);
    let arc_ov = scene_overlays_with_all_cues_from_world(
        &world,
        t0,
        &settings,
        &cel_state,
        &spark_state,
        &rest_state,
    );
    assert!(arc_ov.rest_cup.is_none());
    assert!(arc_ov.stretch_arc.is_some_and(|a| a.intensity > 0.5));
    let arc_frame = draw(arc_ov).frame;
    assert_ne!(base.frame.rgba, arc_frame.rgba);
    assert_ne!(cup_frame.rgba, arc_frame.rgba);
    assert!(!arc_frame.diagnostics().is_clipped);

    world.tick_rest_cue(&mut rest_state, REST_CUE_DURATION_MS);
    let after_arc = scene_overlays_with_all_cues_from_world(
        &world,
        t0,
        &settings,
        &cel_state,
        &spark_state,
        &rest_state,
    );
    assert!(after_arc.rest_cup.is_none() && after_arc.stretch_arc.is_none());

    // 4. 免打扰 / PasswordFocus / DragHeld / RequestQuit 四种门控下必须返回 None
    for gate in 0..4 {
        let mut gw = test_world(860 + gate);
        let gc = CelebrationCueState::new();
        let gs = MoodSparkCueState::new();
        let mut gr = RestCueState::new();
        assert!(gw.trigger_rest_cue(&mut gr, RestCueKind::WaterCup));
        gw.tick_rest_cue(&mut gr, 500);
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
        let ov = scene_overlays_with_all_cues_from_world(&gw, t0, &settings, &gc, &gs, &gr);
        assert!(
            ov.rest_cup.is_none() && ov.stretch_arc.is_none(),
            "gate={gate} 命中时必须隐藏休息提醒微特效"
        );
    }
}
