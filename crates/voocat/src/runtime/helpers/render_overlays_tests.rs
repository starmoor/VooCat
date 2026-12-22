//! 运行时场景只读叠层映射辅助的离线单元测试（覆盖激光、毛线球、氛围、微天气、晒太阳、抓板、肉垫爪印与暖绒猫窝）。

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
    let bo = scene_overlays_from_world(&brk, at, &s);
    assert!(bo.focus_guard.is_none());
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
