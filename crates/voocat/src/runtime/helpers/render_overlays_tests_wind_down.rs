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
