//! 运行时场景只读叠层映射辅助：将内核激光、氛围、毛线球、微天气与逗猫神态映射为渲染叠加参数。
//! 子模块导航：活动与扩展叠层映射 `render_overlays_scene`；离线单元测试 `tests`、`ambient_tests`、`hand_play_tests`、`plant_tests`。

use whisker_core::{
    behavior::Behavior,
    event::WeatherKind,
    gaze::CoverPhase,
    geom::safe_scale,
    pose::{CAT_TOP, SCENE_SIZE},
    rig::RigPose,
    world::{
        AmbientMoodKind, AmbientMoodState, EngagementSnapshot, HandPlayReaction, LaserVisualState,
        WaterBowlPhase, WeatherVisualState, World, YarnVisualState,
    },
};
use whisker_render::{
    cat::{AmbientFxStyle, AmbientKind, PounceDustStyle, WeatherFxKind, WeatherFxStyle},
    stage_prop::RollingYarnStyle,
};

use super::super::*;

#[path = "render_overlays_scene.rs"]
mod render_overlays_scene;
#[cfg(test)]
use render_overlays_scene::{
    breathing_aura_overlay_from_snapshot, breathing_aura_overlay_from_world,
    cozy_nest_overlay_from_status, cozy_nest_overlay_from_world, desk_plant_overlay_from_snapshot,
    desk_plant_overlay_from_world, focus_ring_overlay_from_world, pawprints_overlay_from_state,
    sunbath_overlay_from_intensity, water_bowl_overlay_from_snapshot,
    water_bowl_overlay_from_world,
};
pub(super) use render_overlays_scene::{
    extended_activity_overlay_from_world, scene_overlays_from_world,
};
#[cfg(test)]
use whisker_core::{
    stage_prop::PropKind,
    world::{
        BreathingPhase, BreathingSnapshot, NestStatus, PawprintsVisualState, PlantSnapshot,
        PlantStage, WaterBowlSnapshot,
    },
};
#[cfg(test)]
use whisker_render::cat::PawprintPalette;

/// 运行时开启「深夜月光柔化」时的默认色调强度（与预览基线一致）。
pub(super) const MOONLIGHT_TINT_STRENGTH: f32 = 0.55;

/// 纯只读辅助：从持久化设置映射整窗气泡皮肤与深夜月光柔化参数（默认关闭保持 0-diff）。
pub(super) fn scene_style_from_settings(
    settings: &crate::settings::AppSettings,
) -> scene::SceneStyle {
    scene::SceneStyle {
        bubble_skin: settings.bubble_skin_kind(),
        moonlight_strength: if settings.moonlight_tint {
            MOONLIGHT_TINT_STRENGTH
        } else {
            0.0
        },
    }
}

/// 纯只读辅助：基于基础 `Look` 按配置字符串（支持单件或逗号分隔多槽位）附加小配饰，非法值安全回落为空集合。
#[cfg(test)]
pub(in crate::runtime) fn look_with_accessory(
    base: &whisker_render::cat::Look,
    accessory: &str,
) -> whisker_render::cat::Look {
    let set = whisker_render::AccessorySet::parse_csv(accessory)
        .unwrap_or(whisker_render::AccessorySet::EMPTY);
    base.with_accessories(set)
}

fn finite_or(v: f32, fallback: f32) -> f32 {
    if v.is_finite() { v } else { fallback }
}

/// 消费 `World::engagement_snapshot()`，在自然鼠标逗猫（`TiltWatch` / `PawSwipe`）期间叠加克制、灵动的真猫神态；
/// `Ignore` / `None`、未激活、勿扰或隐私捂眼门控下严格返回原始 `RigPose`（零侵入 0-diff），绝不叠加头顶符号。
pub(super) fn apply_hand_play_expression(rig: &RigPose, world: &World, now: MonoMs) -> RigPose {
    apply_hand_play_expression_from_snapshot(
        rig,
        world.engagement_snapshot(),
        world.cover_phase(),
        world.do_not_disturb(),
        now,
    )
}

fn apply_hand_play_expression_from_snapshot(
    rig: &RigPose,
    snap: EngagementSnapshot,
    cover_phase: CoverPhase,
    do_not_disturb: bool,
    now: MonoMs,
) -> RigPose {
    if do_not_disturb || cover_phase != CoverPhase::Off || !snap.hand_play_active {
        return *rig;
    }
    let t = (now.0 as f32 / 1000.0).rem_euclid(600.0);
    let mut out = *rig;
    match snap.hand_play_reaction {
        HandPlayReaction::None | HandPlayReaction::Ignore => return *rig,
        HandPlayReaction::TiltWatch => {
            let sway = (t * 2.2).sin();
            out.pupil_scale = (finite_or(out.pupil_scale, 1.0) * 1.12).clamp(0.5, 1.35);
            out.ear_l = (finite_or(out.ear_l, 0.0) + 4.0).clamp(-35.0, 28.0);
            out.ear_r = (finite_or(out.ear_r, 0.0) + 3.0).clamp(-35.0, 28.0);
            out.head_tilt = (finite_or(out.head_tilt, 0.0) + 6.5 + sway * 1.4).clamp(-22.0, 22.0);
            out.eye_open = finite_or(out.eye_open, 1.0).clamp(0.95, 1.08);
            out.brow_press = (finite_or(out.brow_press, 0.0) - 0.12).clamp(-0.5, 1.0);
        }
        HandPlayReaction::PawSwipe => {
            let beat = (t * 5.2).sin();
            let lift = (0.5 + 0.5 * beat) * 6.5;
            out.pupil_scale = (finite_or(out.pupil_scale, 1.0) * 1.22).clamp(0.5, 1.40);
            out.ear_l = (finite_or(out.ear_l, 0.0) + 6.5).clamp(-35.0, 28.0);
            out.ear_r = (finite_or(out.ear_r, 0.0) + 5.5).clamp(-35.0, 28.0);
            out.head_tilt = (finite_or(out.head_tilt, 0.0) + 4.2 + beat * 1.8).clamp(-22.0, 22.0);
            out.eye_open = finite_or(out.eye_open, 1.0).clamp(1.0, 1.12);
            out.legs[0].paw[1] = (finite_or(out.legs[0].paw[1], 162.0) - lift).clamp(48.0, 178.0);
            out.legs[0].paw_spread =
                (finite_or(out.legs[0].paw_spread, 0.0) + 0.18).clamp(0.0, 1.0);
        }
    }
    out
}

/// 明确互动（投喂/喝水）触发头顶小爱心的瞬态反馈窗口时长（毫秒）。
pub(super) const HAPPY_HEARTS_WINDOW_MS: u64 = 2_500;
/// 瞬态反馈窗口的淡入/淡出过渡时长（毫秒）。
const HAPPY_HEARTS_FADE_MS: f32 = 350.0;
/// 毛线球在 `192×288` 逻辑画布内的水平安全区边界（为球体轮廓与尾线预留 32px 边距，避免 2x DPI 裁切）。
pub(super) const YARN_SAFE_X: (f32, f32) = (32.0, SCENE_SIZE.0 - 32.0);
/// 毛线球在 `192×288` 逻辑画布内的垂直安全区边界（保持落在猫体地面安全区）。
pub(super) const YARN_SAFE_Y: (f32, f32) = (CAT_TOP + 24.0, SCENE_SIZE.1 - 24.0);

/// 将 `World::yarn_visual_state()` 的工作区逻辑坐标换算为 `192×288` 整窗逻辑画布的前景毛线球叠加参数，
/// 并在激活态将球体中心兜底夹紧在窗口安全区内，确保 1x/2x DPI 下毛线球与细毛线尾均清晰可见。
pub(super) fn yarn_overlay_from_world(
    vis: &YarnVisualState,
    win_pos: Point,
    scale: f32,
) -> Option<scene::YarnOverlay> {
    if !vis.active || !vis.x.is_finite() || !vis.y.is_finite() {
        return None;
    }
    let s = safe_scale(scale);
    let raw_x = vis.x - win_pos.x as f32 / s;
    let raw_y = vis.y - win_pos.y as f32 / s;
    if !raw_x.is_finite() || !raw_y.is_finite() {
        return None;
    }
    let lx = raw_x.clamp(YARN_SAFE_X.0, YARN_SAFE_X.1);
    let ly = raw_y.clamp(YARN_SAFE_Y.0, YARN_SAFE_Y.1);
    let spin = if vis.spin_rad.is_finite() {
        vis.spin_rad
    } else {
        0.0
    };
    let squash = if vis.bounce_squash.is_finite() {
        vis.bounce_squash
    } else {
        0.0
    };
    let height = if vis.bounce_height.is_finite() {
        vis.bounce_height
    } else {
        0.0
    };
    let style = RollingYarnStyle::new((lx, ly), spin)
        .with_velocity(vis.normalized_vx())
        .with_bounce(squash, height);
    Some(scene::YarnOverlay { style })
}

/// 计算 `[0, window_ms)` 瞬态反馈窗口内的平滑淡入淡出包络系数（超时自动返回 `None`）。
fn transient_window_envelope(elapsed_ms: u64, window_ms: u64) -> Option<f32> {
    if elapsed_ms >= window_ms || window_ms == 0 {
        return None;
    }
    let t = elapsed_ms as f32;
    let w = window_ms as f32;
    let fade = HAPPY_HEARTS_FADE_MS.min(w * 0.45);
    let env = if t < fade {
        0.25 + 0.75 * (t / fade)
    } else if t > w - fade {
        ((w - t) / fade).clamp(0.0, 1.0)
    } else {
        1.0
    };
    (env > 0.01).then_some(env)
}

/// 仅在明确互动（抚摸呼噜、踩奶、投喂/喝水 2.5s 瞬态反馈窗口）期间允许头顶小爱心显现，
/// 严禁在普通 `Idle`/`Walk` 状态常驻显示。
fn happy_hearts_action_envelope(world: &World) -> Option<f32> {
    let treat = world.treat_status();
    if treat.active {
        return transient_window_envelope(treat.elapsed_ms, HAPPY_HEARTS_WINDOW_MS);
    }
    let bowl = world.water_bowl_snapshot();
    if bowl.active
        && matches!(
            bowl.phase,
            WaterBowlPhase::Lapping | WaterBowlPhase::Praising
        )
    {
        return transient_window_envelope(bowl.elapsed_ms, HAPPY_HEARTS_WINDOW_MS);
    }
    let pet = world.petting_status();
    if pet.purring && pet.purr_intensity.is_finite() && pet.purr_intensity > 0.01 {
        return Some(pet.purr_intensity.clamp(0.0, 1.0));
    }
    if world.behavior() == Behavior::Knead {
        return Some(1.0);
    }
    None
}

/// 动作强绑定地消费内核 `World::ambient_mood_state(now)`：
/// - `SleepZzz` 仅在真正睡眠/入窝蜷睡时显示；
/// - `HappyHearts` 仅在明确互动及 2.5s 瞬态反馈窗口内淡入淡出，禁止在普通 `Idle`/`Walk` 常驻；
/// - `MorningGlow` / `NightMoon` 实机停用头顶常驻图标（由微天气与月光柔化承担）。
pub(super) fn ambient_overlay_from_world(
    world: &World,
    now: MonoMs,
) -> Option<scene::AmbientOverlay> {
    if world.do_not_disturb() || world.cover_phase() != CoverPhase::Off {
        return None;
    }
    let mut state = world.ambient_mood_state(now)?;
    match state.kind {
        AmbientMoodKind::SleepZzz => {
            if world.behavior() != Behavior::Sleep && !world.nest_status().occupied {
                return None;
            }
        }
        AmbientMoodKind::HappyHearts => {
            let env = happy_hearts_action_envelope(world)?;
            state.intensity *= env;
        }
        AmbientMoodKind::NightMoon | AmbientMoodKind::MorningGlow => return None,
    }
    ambient_overlay_from_state(state)
}

fn ambient_overlay_from_state(state: AmbientMoodState) -> Option<scene::AmbientOverlay> {
    if !state.intensity.is_finite() || !state.phase_sec.is_finite() {
        return None;
    }
    let intensity = state.intensity.clamp(0.0, 1.0);
    if intensity <= 0.005 {
        return None;
    }
    let (kind, period_sec, anchor) = match state.kind {
        AmbientMoodKind::SleepZzz => (AmbientKind::SleepZzz, 3.6, (148.0, 46.0)),
        AmbientMoodKind::HappyHearts => (AmbientKind::HappyHearts, 2.6, (148.0, 42.0)),
        AmbientMoodKind::NightMoon | AmbientMoodKind::MorningGlow => return None,
    };
    let phase = (state.phase_sec / period_sec).rem_euclid(1.0);
    let mut style = AmbientFxStyle::new(kind, phase).with_anchor(anchor);
    style.intensity = intensity;
    Some(scene::AmbientOverlay { style })
}

/// 直接消费内核 `World::weather_visual_state(now)`，将桌面微天气映射为场景安全区叠层参数。
pub(super) fn weather_overlay_from_world(
    world: &World,
    now: MonoMs,
) -> Option<scene::WeatherOverlay> {
    world
        .weather_visual_state(now)
        .and_then(weather_overlay_from_state)
}

fn weather_overlay_from_state(state: WeatherVisualState) -> Option<scene::WeatherOverlay> {
    if !state.intensity.is_finite() || !state.phase_secs.is_finite() {
        return None;
    }
    let intensity = state.intensity.clamp(0.0, 1.0);
    if intensity <= 0.005 {
        return None;
    }
    let (kind, period_sec) = match state.kind {
        WeatherKind::Clear => return None,
        WeatherKind::Sunbeam => (WeatherFxKind::Sunbeam, 5.6),
        WeatherKind::Rain => (WeatherFxKind::Rain, 1.4),
        WeatherKind::Snow => (WeatherFxKind::Snow, 4.8),
        WeatherKind::Leaves => (WeatherFxKind::Leaves, 4.2),
    };
    let phase = (state.phase_secs / period_sec).rem_euclid(1.0);
    Some(scene::WeatherOverlay {
        style: WeatherFxStyle::new(kind, phase).with_intensity(intensity),
    })
}

/// 将 `World::laser_visual_state()` 的扑击尘土坐标换算为 `192×288` 整窗逻辑画布叠加参数。
/// 实机已退场困在窗口小盒内的激光红点光斑（`dot` 恒为 `None`），仅保留扑击落地尘土。
pub(super) fn laser_overlay_from_world(
    vis: &LaserVisualState,
    win_pos: Point,
    scale: f32,
) -> Option<scene::LaserOverlay> {
    let s = safe_scale(scale);
    let (win_lx, win_ly) = (win_pos.x as f32 / s, win_pos.y as f32 / s);
    let ((w, h), pad) = (SCENE_SIZE, 28.0);
    let in_view = |(x, y): (f32, f32)| {
        x.is_finite() && y.is_finite() && x >= -pad && x <= w + pad && y >= -pad && y <= h + pad
    };

    let dust = vis.landing_dust.and_then(|d| {
        let center = (d.x - win_lx, d.y - win_ly);
        if !in_view(center) {
            return None;
        }
        let mut style = PounceDustStyle::new(center, d.decay);
        style.intensity = d.impact.clamp(0.35, 1.0);
        Some(style)
    });

    dust.map(|dust| scene::LaserOverlay {
        dot: None,
        dust: Some(dust),
    })
}

#[cfg(test)]
#[path = "render_overlays_ambient_tests.rs"]
mod ambient_tests;
#[cfg(test)]
#[path = "render_overlays_hand_play_tests.rs"]
mod hand_play_tests;
#[cfg(test)]
#[path = "render_overlays_plant_tests.rs"]
mod plant_tests;
#[cfg(test)]
#[path = "render_overlays_tests.rs"]
mod tests;
