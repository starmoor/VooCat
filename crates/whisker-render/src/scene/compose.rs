//! 整窗合成核心绘制与安全区辅助：承载全量叠加槽位、外观风格与扩展前端叠层 `SceneOverlays` 的合成实现。

use std::io;

use whisker_core::{
    behavior::WindowOccluder,
    onboard::OnboardVisual,
    pose::{CAT_TOP, SCENE_SIZE},
    rig::RigPose,
    stage_prop::PropLayer,
};

use crate::{
    bubble::SpeechBubble,
    canvas::{Canvas, ShadowStyle},
    cat::{self, Look},
    stage_prop,
    text::Font,
};

use super::{
    Scene, breathing_aura, bubble, desk_plant, focus_guard, focus_ring, layers,
    overlays::{
        AmbientOverlay, ExtendedActivityOverlay, LaserOverlay, SceneOverlays, SceneStyle,
        SpriteOverlay, WeatherOverlay, YarnOverlay,
    },
    pomodoro_capsule, water_bowl,
};

/// 执行整窗核心合成（由 `scene::render_rig_with_scene_overlays_ext` 转发调用）。
#[allow(clippy::too_many_arguments)]
pub(super) fn compose_scene(
    rig: &RigPose,
    look: &Look,
    speech: Option<SpeechBubble<'_>>,
    onboard: Option<&OnboardVisual>,
    font: Option<&Font>,
    scale: f32,
    occluders: &[WindowOccluder],
    shadow_style: ShadowStyle,
    sprite: Option<SpriteOverlay<'_>>,
    laser: Option<LaserOverlay>,
    ambient: Option<AmbientOverlay>,
    yarn: Option<YarnOverlay>,
    weather: Option<WeatherOverlay>,
    activity: Option<ExtendedActivityOverlay>,
    scene_style: SceneStyle,
    overlays: SceneOverlays,
) -> io::Result<Scene> {
    let rig = &cat::finite_rig(*rig);
    let (w, h) = (SCENE_SIZE.0 as u32, SCENE_SIZE.1 as u32);
    let mut cv = Canvas::new(w, h, scale).ok_or_else(|| io::Error::other("窗口尺寸非法"))?;
    if let Some(ob) = onboard {
        stage_prop::draw_onboard_layer(&mut cv, look, rig, ob, font, PropLayer::BehindCat);
    }
    if let Some(aura) = activity.and_then(|a| a.breathing_aura) {
        breathing_aura::draw_breathing_aura(&mut cv, aura, (0.0, CAT_TOP));
    }
    if let Some(sunbath) = activity.and_then(|a| a.sunbath) {
        cat::draw_sunbath_glow(&mut cv, sunbath, (0.0, CAT_TOP));
    }
    if let Some(pawprints) = activity.and_then(|a| a.pawprints) {
        cat::draw_pawprints(&mut cv, pawprints.style, (0.0, CAT_TOP));
    }
    if let Some(nest) = activity.and_then(|a| a.cozy_nest) {
        cat::draw_cozy_nest_back(&mut cv, nest.style, (0.0, CAT_TOP));
    }

    let show_cat = onboard.is_none_or(|ob| ob.show_cat);
    if show_cat && !layers::try_draw_sprite(&mut cv, rig, sprite) {
        cat::draw_rig_at(&mut cv, rig, look, (0.0, CAT_TOP))
            .ok_or_else(|| io::Error::other("猫没画出来"))?;
    }
    layers::apply_occluders(&mut cv, occluders, shadow_style);

    if let Some(ob) = onboard {
        stage_prop::draw_onboard_layer(&mut cv, look, rig, ob, font, PropLayer::InFrontOfCat);
    }
    if let Some(nest) = activity.and_then(|a| a.cozy_nest) {
        cat::draw_cozy_nest_front(&mut cv, nest.style, (0.0, CAT_TOP));
    }
    if let Some(bowl) = activity.and_then(|a| a.water_bowl) {
        water_bowl::draw_water_bowl(&mut cv, bowl, (0.0, CAT_TOP));
    }
    if let Some(plant) = activity.and_then(|a| a.desk_plant) {
        desk_plant::draw_desk_plant(&mut cv, plant, (0.0, CAT_TOP));
    }

    // 前景可拨动滚动毛线球叠加层（带安全区裁剪与防 NaN 守卫，绝不侵入气泡区）
    if let Some(yarn_ov) = yarn {
        draw_yarn_overlay_in_safe_zone(&mut cv, look, yarn_ov);
    }

    // 氛围粒子、微天气、猫抓板木屑与闲置微剧场均合成在猫身安全区、气泡之下
    if let Some(amb) = ambient {
        cat::draw_ambient_fx(&mut cv, amb.style, (0.0, CAT_TOP));
    }
    if let Some(w_ov) = weather {
        cat::draw_weather_fx(&mut cv, w_ov.style, (0.0, CAT_TOP));
    }
    if let Some(scratch) = activity.and_then(|a| a.scratch) {
        cat::draw_scratch_sparks(&mut cv, scratch, (0.0, CAT_TOP));
    }
    if let Some(theater) = overlays.idle_theater {
        cat::draw_idle_theater(&mut cv, theater, (0.0, CAT_TOP));
    }
    if let Some(fx) = overlays.ritual_fx {
        cat::draw_ritual_fx(&mut cv, fx, (0.0, CAT_TOP));
    }
    if let Some(cel) = overlays.celebration {
        cat::draw_celebration_fx(&mut cv, cel, (0.0, CAT_TOP));
    }
    if let Some(glow) = overlays.wind_down_glow {
        cat::draw_wind_down_glow(&mut cv, glow, (38.0, CAT_TOP + 42.0));
    }
    if let Some(lamp) = overlays.night_lamp {
        cat::draw_night_lamp(&mut cv, lamp, (158.0, CAT_TOP + 126.0));
    }
    if let Some(cup) = overlays.rest_cup {
        cat::draw_rest_cup(&mut cv, cup, (34.0, CAT_TOP + 124.0));
    }
    if let Some(arc) = overlays.stretch_arc {
        cat::draw_stretch_arc(&mut cv, arc, (96.0, CAT_TOP + 92.0));
    }
    if let Some(dew) = overlays.dew_drop {
        cat::draw_dew_drop(&mut cv, dew, (32.0, CAT_TOP + 82.0));
    }
    if let Some(sun) = overlays.morning_sun {
        cat::draw_morning_sun(&mut cv, sun, (158.0, CAT_TOP + 88.0));
    }
    if let Some(spark) = overlays.mood_spark {
        cat::draw_mood_spark(&mut cv, spark, (148.0, CAT_TOP + 54.0));
    }
    if let Some(ring) = activity.and_then(|a| a.focus_ring) {
        focus_ring::draw_focus_ring(&mut cv, ring, (0.0, CAT_TOP));
    }
    if let Some(capsule) = overlays.pomodoro_capsule {
        pomodoro_capsule::draw_pomodoro_capsule(&mut cv, capsule, (0.0, CAT_TOP));
    }
    if let Some(guard) = overlays.focus_guard {
        focus_guard::draw_focus_guard(&mut cv, guard, (0.0, CAT_TOP));
    }

    if let Some(ov) = laser {
        if let Some(dust) = ov.dust {
            cat::draw_pounce_dust(&mut cv, dust, (0.0, 0.0));
        }
        if let Some(dot) = ov.dot {
            cat::draw_laser_dot(&mut cv, dot, (0.0, 0.0));
        }
    }

    let placed = bubble::place_bubble(
        &mut cv,
        rig,
        speech,
        onboard,
        font,
        scale,
        scene_style.bubble_skin,
    )?;
    let mut frame = cv.into_frame();
    if scene_style.moonlight_strength > 0.0 {
        crate::frame::apply_moonlight_tint(&mut frame, scene_style.moonlight_strength);
    }
    Ok(Scene {
        frame,
        bubble_tail: placed.tail,
        bubble_rect: placed.rect,
        bubble_actions: placed.actions,
    })
}

fn draw_yarn_overlay_in_safe_zone(cv: &mut Canvas, look: &Look, ov: YarnOverlay) {
    let (cx, cy) = ov.style.center;
    let r = ov.style.radius;
    if !cx.is_finite() || !cy.is_finite() || !r.is_finite() || r <= 0.5 {
        return;
    }
    let pad = r.clamp(6.0, 32.0) * 3.5;
    let in_x = (-pad..=SCENE_SIZE.0 + pad).contains(&cx);
    let in_y = (CAT_TOP - pad * 0.25..=SCENE_SIZE.1 + pad).contains(&cy);
    if in_x && in_y {
        stage_prop::draw_rolling_yarn_ball(cv, look, ov.style, (0.0, 0.0));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cat::IdleTheaterKind;
    use whisker_core::pose::Pose;

    #[test]
    fn scene_overlays_default_matches_legacy_and_idle_theater_renders() {
        let rig = RigPose::from_pose(&Pose::default());
        let look = Look::orange();

        let base = crate::scene::render_rig_with_style(
            &rig,
            &look,
            None,
            None,
            None,
            1.0,
            &[],
            ShadowStyle::Dark,
            None,
            None,
            None,
            None,
            None,
            None,
            SceneStyle::default(),
        )
        .unwrap();
        let with_default = crate::scene::render_rig_with_scene_overlays_ext(
            &rig,
            &look,
            None,
            None,
            None,
            1.0,
            &[],
            ShadowStyle::Dark,
            None,
            None,
            None,
            None,
            None,
            None,
            SceneStyle::default(),
            SceneOverlays::default(),
        )
        .unwrap();
        assert_eq!(base.frame.rgba, with_default.frame.rgba);

        let with_bug = crate::scene::render_rig_with_scene_overlays_ext(
            &rig,
            &look,
            None,
            None,
            None,
            1.0,
            &[],
            ShadowStyle::Dark,
            None,
            None,
            None,
            None,
            None,
            None,
            SceneStyle::default(),
            SceneOverlays {
                pomodoro_capsule: None,
                idle_theater: Some(cat::IdleTheaterSpec::new(IdleTheaterKind::TinyBug, 0.3)),
                focus_guard: None,
                ritual_fx: None,
                celebration: None,
                mood_spark: None,
                wind_down_glow: None,
                night_lamp: None,
                rest_cup: None,
                stretch_arc: None,
                dew_drop: None,
                morning_sun: None,
            },
        )
        .unwrap();
        assert_ne!(base.frame.rgba, with_bug.frame.rgba);
    }
}
