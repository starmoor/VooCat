//! 运行时场景叠层测试子模块：覆盖小水碗、外观风格、专注环、呼吸光环、静默门控、仪式感与轻庆祝彩屑。

use super::super::render_overlays_scene::{
    scene_overlays_with_celebration_from_world, scene_overlays_with_cues_from_world,
};
use super::*;
use whisker_core::world::{
    CELEBRATION_CUE_DURATION_MS, CelebrationCueState, MOOD_SPARK_CUE_DURATION_MS, MoodSparkCueKind,
    MoodSparkCueState,
};

#[test]
fn water_bowl_overlay_maps_phases_clamps_coords_and_guards_hidden() {
    let snap = |active, phase, offset, ripple| WaterBowlSnapshot {
        phase,
        active,
        elapsed_ms: 500,
        bowl_offset_px: offset,
        ripple_phase: ripple,
        drinks_today: 2,
        streak_active: true,
    };
    for (a, ph, off, r) in [
        (false, WaterBowlPhase::Hidden, (38.0, 0.0), 0.0),
        (true, WaterBowlPhase::Hidden, (38.0, 0.0), 0.0),
        (false, WaterBowlPhase::Lapping, (38.0, 0.0), 0.4),
        (true, WaterBowlPhase::Lapping, (f32::NAN, 0.0), 0.3),
        (true, WaterBowlPhase::Praising, (38.0, 0.0), f32::INFINITY),
    ] {
        assert!(water_bowl_overlay_from_snapshot(snap(a, ph, off, r)).is_none());
    }

    let lap =
        water_bowl_overlay_from_snapshot(snap(true, WaterBowlPhase::Lapping, (120.0, -80.0), 1.35))
            .unwrap();
    assert_eq!(lap.phase, scene::WaterBowlVisualPhase::Lapping);
    assert_eq!(lap.offset_px, (52.0, -24.0));
    assert!((lap.ripple_phase - 0.35).abs() < 1e-5);
    let praise =
        water_bowl_overlay_from_snapshot(snap(true, WaterBowlPhase::Praising, (-90.0, 40.0), -0.2))
            .unwrap();
    assert_eq!(praise.phase, scene::WaterBowlVisualPhase::Praising);
    assert_eq!(praise.offset_px, (-52.0, 14.0));
    assert!((praise.ripple_phase - 0.8).abs() < 1e-5);
    // 真实 World 链路：触发 DrinkTogether 后立即可见，勿扰开启即静默
    let idle_rig = RigPose::from_pose(&Pose::default());
    let mut world = test_world(29);
    assert!(water_bowl_overlay_from_world(&world).is_none());
    world.handle(Event::DrinkTogether);
    let active_ov =
        extended_activity_overlay_from_world(&world, &idle_rig, MonoMs(2_000), 1.0).unwrap();
    let bowl = active_ov.water_bowl.unwrap();
    assert_eq!(bowl.phase, scene::WaterBowlVisualPhase::Approaching);
    assert!(bowl.offset_px.0.abs() <= 52.0);
    world.set_do_not_disturb(true);
    assert!(water_bowl_overlay_from_world(&world).is_none());
}

#[test]
fn scene_style_wires_bubble_skin_and_moonlight_tint_without_background_pollution() {
    use whisker_render::bubble::{BubbleKind, BubbleSkin, SpeechBubble};
    let mut settings = crate::settings::AppSettings::default();
    let def_style = scene_style_from_settings(&settings);
    assert_eq!(def_style.bubble_skin, BubbleSkin::Default);
    assert_eq!(def_style.moonlight_strength, 0.0);
    settings.bubble_skin = "warm-note".into();
    let warm_style = scene_style_from_settings(&settings);
    assert_eq!(warm_style.bubble_skin, BubbleSkin::WarmNote);
    assert_eq!(warm_style.moonlight_strength, 0.0);
    settings.bubble_skin = "starlight".into();
    settings.moonlight_tint = true;
    let star_style = scene_style_from_settings(&settings);
    assert_eq!(star_style.bubble_skin, BubbleSkin::Starlight);
    assert!((star_style.moonlight_strength - MOONLIGHT_TINT_STRENGTH).abs() < 1e-6);
    let rig = RigPose::from_pose(&Pose::default());
    let look = Look::orange();
    let font = whisker_render::text::Font::load_system().ok();
    let speech = font
        .as_ref()
        .map(|_| SpeechBubble::new("晚安喵", BubbleKind::Passive));
    let rs = |st| {
        scene::render_rig_with_style(
            &rig,
            &look,
            speech,
            None,
            font.as_ref(),
            1.0,
            &[],
            scene::ShadowStyle::Dark,
            None,
            None,
            None,
            None,
            None,
            None,
            st,
        )
        .unwrap()
    };
    let base = scene::render_rig_with_extended_overlays(
        &rig,
        &look,
        speech,
        None,
        font.as_ref(),
        1.0,
        &[],
        scene::ShadowStyle::Dark,
        None,
        None,
        None,
        None,
        None,
        None,
    )
    .unwrap();
    assert_eq!(base.frame.rgba, rs(def_style).frame.rgba);
    let moonlight = rs(star_style);
    assert_ne!(base.frame.rgba, moonlight.frame.rgba);
    for (a, b) in base
        .frame
        .rgba
        .chunks_exact(4)
        .zip(moonlight.frame.rgba.chunks_exact(4))
    {
        if a[3] == 0 {
            assert_eq!(b, [0, 0, 0, 0], "透明背景像素不得被污染");
        }
        assert!(b[0] <= b[3] && b[1] <= b[3] && b[2] <= b[3]);
    }
}

#[test]
fn focus_ring_overlay_wires_pomodoro_progress_and_guards_idle_or_dnd() {
    use whisker_core::pomodoro::{PomodoroCommand, PomodoroConfig, PomodoroPreset};
    let mut world = test_world(37);
    let t0 = MonoMs(10_000);
    assert!(focus_ring_overlay_from_world(&world, t0).is_none());
    world.handle(Event::Tick { now: t0 });
    world.handle(Event::Pomodoro(PomodoroCommand::Start(
        PomodoroConfig::from_preset(PomodoroPreset::Classic),
    )));
    let mid = MonoMs(t0.0 + 12 * 60_000 + 30_000);
    let ring = focus_ring_overlay_from_world(&world, mid).unwrap();
    assert_eq!(ring.mode, scene::FocusRingMode::Focus);
    assert!((ring.progress - 0.5).abs() < 0.01);
    world.set_do_not_disturb(true);
    assert!(focus_ring_overlay_from_world(&world, mid).is_none());
    world.set_do_not_disturb(false);
    world.handle(Event::Tick { now: mid });
    world.handle(Event::Pomodoro(PomodoroCommand::Skip));
    let brk = focus_ring_overlay_from_world(&world, MonoMs(mid.0 + 60_000)).unwrap();
    assert_eq!(brk.mode, scene::FocusRingMode::Break);
    assert!((brk.progress - 0.2).abs() < 0.01);
    world.handle(Event::Pomodoro(PomodoroCommand::Stop));
    assert!(focus_ring_overlay_from_world(&world, MonoMs(mid.0 + 61_000)).is_none());
}

#[test]
fn breathing_aura_overlay_wires_live_phases_cancellation_and_dnd_guards() {
    use whisker_core::world::BREATHING_PHASE_MS;
    let bad_snap = |active, phase_progress| BreathingSnapshot {
        active,
        phase: BreathingPhase::Inhale,
        phase_progress,
        remaining_secs: 48,
        cycle: 1,
        total_cycles: 3,
    };
    assert!(breathing_aura_overlay_from_snapshot(bad_snap(false, 0.5)).is_none());
    assert!(breathing_aura_overlay_from_snapshot(bad_snap(true, f32::NAN)).is_none());
    assert!(breathing_aura_overlay_from_snapshot(bad_snap(true, f32::INFINITY)).is_none());

    let idle_rig = RigPose::from_pose(&Pose::default());
    let mut world = test_world(53);
    let t0 = MonoMs(5_000);
    world.handle(Event::Tick { now: t0 });
    assert!(breathing_aura_overlay_from_world(&world).is_none());
    assert!(extended_activity_overlay_from_world(&world, &idle_rig, t0, 1.0).is_none());
    world.handle(Event::ToggleBreathingGuide { enable: Some(true) });
    let expected = [
        (BREATHING_PHASE_MS / 2, scene::BreathingAuraPhase::Inhale),
        (
            BREATHING_PHASE_MS + BREATHING_PHASE_MS / 2,
            scene::BreathingAuraPhase::HoldIn,
        ),
        (
            BREATHING_PHASE_MS * 2 + BREATHING_PHASE_MS / 2,
            scene::BreathingAuraPhase::Exhale,
        ),
        (
            BREATHING_PHASE_MS * 3 + BREATHING_PHASE_MS / 2,
            scene::BreathingAuraPhase::HoldOut,
        ),
    ];
    for (dt, want_phase) in expected {
        let now = MonoMs(t0.0 + dt);
        world.handle(Event::Tick { now });
        let ov = extended_activity_overlay_from_world(&world, &idle_rig, now, 1.0).unwrap();
        let aura = ov.breathing_aura.unwrap();
        assert_eq!(aura.phase, want_phase);
        assert!((0.4..=0.6).contains(&aura.progress));
    }
    world.set_do_not_disturb(true);
    assert!(breathing_aura_overlay_from_world(&world).is_none());
    world.set_do_not_disturb(false);
    assert!(breathing_aura_overlay_from_world(&world).is_some());
    world.handle(Event::ToggleBreathingGuide {
        enable: Some(false),
    });
    assert!(breathing_aura_overlay_from_world(&world).is_none());
}

#[test]
fn scene_overlays_silent_when_dnd_password_cover_or_departing() {
    use whisker_core::pomodoro::{PomodoroCommand, PomodoroConfig, PomodoroPreset};
    let s = crate::settings::AppSettings::default();
    let (t0, at) = (MonoMs(10_000), MonoMs(40_000));
    let mk = || {
        let mut w = test_world(71);
        w.handle(Event::Tick { now: t0 });
        let cfg = PomodoroConfig::from_preset(PomodoroPreset::Classic);
        w.handle(Event::Pomodoro(PomodoroCommand::Start(cfg)));
        w
    };
    let ok = |w: &World, t| {
        let o = scene_overlays_from_world(w, t, &s);
        assert!(
            o.idle_theater.is_none()
                && o.pomodoro_capsule.is_none()
                && o.focus_guard.is_none()
                && o.ritual_fx.is_none()
                && o.celebration.is_none()
        );
    };
    let (mut dnd, mut pwd, mut dep, mut brk) = (mk(), mk(), mk(), mk());
    dnd.set_do_not_disturb(true);
    pwd.handle(Event::PasswordFocus {
        focused: true,
        now: t0,
    });
    dep.handle(Event::RequestQuit {
        reason: "q".into(),
        now: t0,
    });
    brk.handle(Event::Pomodoro(PomodoroCommand::Skip));
    let on = scene_overlays_from_world(&mk(), at, &s);
    assert!(on.pomodoro_capsule.is_some() && on.focus_guard.is_some_and(|g| g.active));
    ok(&test_world(71), at);
    assert!(
        scene_overlays_from_world(&brk, at, &s)
            .focus_guard
            .is_none()
    );
    ok(&dnd, at);
    ok(&pwd, at);
    pwd.handle(Event::Tick {
        now: MonoMs(10_500),
    });
    ok(&pwd, MonoMs(10_500));
    ok(&dep, MonoMs(10_100));
    use whisker_core::world::RitualCueKind as C;
    use whisker_render::cat::RitualFxKind as R;
    for (c, r) in [
        (C::BathShake, R::BathShake),
        (C::TowelRub, R::TowelRub),
        (C::CravingPeek, R::CravingPeek),
    ] {
        let mut w = test_world(73);
        assert!(w.start_ritual_cue(c, t0));
        assert_eq!(
            scene_overlays_from_world(&w, t0, &s)
                .ritual_fx
                .map(|f| f.kind),
            Some(r)
        );
        w.set_do_not_disturb(true);
        ok(&w, t0);
    }
    use whisker_render::cat::{CelebrationFxSpec, IdleTheaterKind, IdleTheaterSpec, RitualFxSpec};
    let (rig, look) = (RigPose::from_pose(&Pose::default()), Look::orange());
    let draw = |ov| {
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
            ov,
        )
        .unwrap()
    };
    let base = draw(scene::SceneOverlays::default());
    let cel = draw(scene::SceneOverlays {
        celebration: Some(CelebrationFxSpec::new(0.4, 7)),
        ..Default::default()
    });
    let both = draw(scene::SceneOverlays {
        celebration: Some(CelebrationFxSpec::new(0.4, 7)),
        ritual_fx: Some(RitualFxSpec::new(R::BathShake, 0.5)),
        idle_theater: Some(IdleTheaterSpec::new(IdleTheaterKind::TinyBug, 0.3)),
        focus_guard: Some(scene::FocusGuardSpec::new(0.2)),
        ..Default::default()
    });
    assert_ne!(base.frame.rgba, cel.frame.rgba);
    assert_ne!(cel.frame.rgba, both.frame.rgba);
    assert!(!cel.frame.diagnostics().is_clipped && !both.frame.diagnostics().is_clipped);
    assert!(
        both.frame
            .rgba
            .chunks_exact(4)
            .all(|px| px[0] <= px[3] && px[1] <= px[3] && px[2] <= px[3])
    );
}

#[test]
fn celebration_cue_maps_lifecycle_gates_and_renders_nonzero_pixels() {
    let settings = crate::settings::AppSettings::default();
    let t0 = MonoMs(10_000);
    let world = test_world(88);
    let mut state = CelebrationCueState::new();

    // 默认空闲态为 None
    assert!(
        scene_overlays_with_celebration_from_world(&world, t0, &settings, &state)
            .celebration
            .is_none()
    );

    // 触发并推进 500ms -> 返回 Some(CelebrationFxSpec) 且绘制非零像素
    assert!(world.trigger_celebration_cue(&mut state, 42));
    world.tick_celebration_cue(&mut state, 500);
    let ov = scene_overlays_with_celebration_from_world(&world, t0, &settings, &state);
    let spec = ov.celebration.expect("播放中应返回 CelebrationFxSpec");
    assert_eq!(spec.seed, 42);
    assert!(spec.intensity > 0.5 && spec.phase > 0.1);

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
    let cel = draw(ov);
    assert_ne!(base.frame.rgba, cel.frame.rgba);
    assert!(!cel.frame.diagnostics().is_clipped);

    // 完整 3_200ms 结束后自动回落 None
    world.tick_celebration_cue(&mut state, CELEBRATION_CUE_DURATION_MS);
    assert!(
        scene_overlays_with_celebration_from_world(&world, t0, &settings, &state)
            .celebration
            .is_none()
    );

    // 四种静默/隐私/拖拽/离场门控下必须返回 None
    for gate in 0..4 {
        let mut gw = test_world(88 + gate);
        let mut gs = CelebrationCueState::new();
        assert!(gw.trigger_celebration_cue(&mut gs, 99));
        gw.tick_celebration_cue(&mut gs, 400);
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
        assert!(
            scene_overlays_with_celebration_from_world(&gw, t0, &settings, &gs)
                .celebration
                .is_none(),
            "gate={gate} 命中时必须隐藏轻庆祝彩屑"
        );
    }
}

#[test]
fn mood_spark_renders_all_four_kinds_coexists_and_stays_silent_when_gated() {
    use whisker_render::cat::{
        CelebrationFxSpec, IdleTheaterKind, IdleTheaterSpec, MoodSparkKind, MoodSparkSpec,
        RitualFxKind, RitualFxSpec,
    };
    let settings = crate::settings::AppSettings::default();
    let t0 = MonoMs(10_000);
    let mut world = test_world(89);
    assert!(
        scene_overlays_from_world(&world, t0, &settings)
            .mood_spark
            .is_none()
    );
    world.set_do_not_disturb(true);
    assert!(
        scene_overlays_from_world(&world, t0, &settings)
            .mood_spark
            .is_none()
    );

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
    for kind in MoodSparkKind::ALL {
        let frame = draw(scene::SceneOverlays {
            mood_spark: Some(MoodSparkSpec::new(kind, 0.4)),
            ..Default::default()
        })
        .frame;
        assert_ne!(base.frame.rgba, frame.rgba, "{kind:?} 应产生可见差异像素");
        assert!(!frame.diagnostics().is_clipped, "{kind:?} 不得触边裁切");
    }
    let all = draw(scene::SceneOverlays {
        celebration: Some(CelebrationFxSpec::new(0.4, 7)),
        ritual_fx: Some(RitualFxSpec::new(RitualFxKind::BathShake, 0.5)),
        idle_theater: Some(IdleTheaterSpec::new(IdleTheaterKind::TinyBug, 0.3)),
        focus_guard: Some(scene::FocusGuardSpec::new(0.2)),
        mood_spark: Some(MoodSparkSpec::new(MoodSparkKind::Affection, 0.5)),
        ..Default::default()
    });
    assert!(!all.frame.diagnostics().is_clipped);
    assert!(
        all.frame
            .rgba
            .chunks_exact(4)
            .all(|px| px[0] <= px[3] && px[1] <= px[3] && px[2] <= px[3])
    );
}

#[test]
fn mood_spark_cue_maps_lifecycle_gates_and_renders_nonzero_pixels() {
    use whisker_render::cat::MoodSparkKind;
    let settings = crate::settings::AppSettings::default();
    let t0 = MonoMs(10_000);
    let world = test_world(90);
    let cel_state = CelebrationCueState::new();
    let mut spark_state = MoodSparkCueState::new();

    // 默认空闲态为 None
    assert!(
        scene_overlays_with_cues_from_world(&world, t0, &settings, &cel_state, &spark_state)
            .mood_spark
            .is_none()
    );

    // 触发并推进 350ms -> 返回 Some(MoodSparkSpec) 且绘制非零像素
    assert!(world.trigger_mood_spark_cue(&mut spark_state, MoodSparkCueKind::Greeting));
    world.tick_mood_spark_cue(&mut spark_state, 350);
    let ov = scene_overlays_with_cues_from_world(&world, t0, &settings, &cel_state, &spark_state);
    let spec = ov.mood_spark.expect("播放中应返回 MoodSparkSpec");
    assert_eq!(spec.kind, MoodSparkKind::Greeting);
    assert!(spec.intensity > 0.5 && spec.phase > 0.1);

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
    let frame = draw(ov).frame;
    assert_ne!(base.frame.rgba, frame.rgba);
    assert!(!frame.diagnostics().is_clipped);

    // 完整 1_400ms 结束后自动回落 None
    world.tick_mood_spark_cue(&mut spark_state, MOOD_SPARK_CUE_DURATION_MS);
    assert!(
        scene_overlays_with_cues_from_world(&world, t0, &settings, &cel_state, &spark_state)
            .mood_spark
            .is_none()
    );

    // 四种静默/隐私/拖拽/离场门控下必须返回 None
    for gate in 0..4 {
        let mut gw = test_world(90 + gate);
        let gc = CelebrationCueState::new();
        let mut gs = MoodSparkCueState::new();
        assert!(gw.trigger_mood_spark_cue(&mut gs, MoodSparkCueKind::Affection));
        gw.tick_mood_spark_cue(&mut gs, 350);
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
        assert!(
            scene_overlays_with_cues_from_world(&gw, t0, &settings, &gc, &gs)
                .mood_spark
                .is_none(),
            "gate={gate} 命中时必须隐藏情绪微火花"
        );
    }
}
