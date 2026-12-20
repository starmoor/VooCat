//! 运行时场景只读叠层映射辅助：将内核激光、氛围、毛线球、微天气、晒太阳、抓板、肉垫爪印、暖绒猫窝与桌面小水碗状态映射为渲染叠加参数。

use whisker_core::{
    event::WeatherKind,
    gaze::CoverPhase,
    geom::safe_scale,
    pomodoro::{PomodoroPhase, PomodoroStatus},
    pose::{CAT_TOP, SCENE_SIZE},
    rig::RigPose,
    stage_prop::{PropKind, PropPhase},
    world::{
        AmbientMoodKind, AmbientMoodState, BreathingPhase, BreathingSnapshot, LaserVisualState,
        NestStatus, PawprintsVisualState, PlantSnapshot, PlantStage, WaterBowlPhase,
        WaterBowlSnapshot, WeatherVisualState, World, YarnVisualState,
    },
};
use whisker_render::{
    cat::{
        AccessoryKind, AmbientFxStyle, AmbientKind, CozyNestStyle, LaserDotStyle, Look,
        PawprintPalette, PawprintsStyle, PounceDustStyle, ScratchSparksStyle, SunbathGlowStyle,
        WeatherFxKind, WeatherFxStyle,
    },
    stage_prop::RollingYarnStyle,
};

use super::super::*;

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

/// 纯只读辅助：基于基础 `Look` 按配置字符串附加小配饰，非法值安全回落为 `AccessoryKind::None`。
pub(in crate::runtime) fn look_with_accessory(base: &Look, accessory: &str) -> Look {
    let kind = AccessoryKind::parse_str(accessory).unwrap_or(AccessoryKind::None);
    base.with_accessory(kind)
}

/// 将 `World::yarn_visual_state()` 的工作区逻辑坐标换算为 `192×288` 整窗逻辑画布的前景毛线球叠加参数。
pub(super) fn yarn_overlay_from_world(
    vis: &YarnVisualState,
    win_pos: Point,
    scale: f32,
) -> Option<scene::YarnOverlay> {
    if !vis.active || !vis.x.is_finite() || !vis.y.is_finite() {
        return None;
    }
    let s = safe_scale(scale);
    let (lx, ly) = (vis.x - win_pos.x as f32 / s, vis.y - win_pos.y as f32 / s);
    let ((w, h), pad) = (SCENE_SIZE, 48.0);
    if lx < -pad || lx > w + pad || ly < CAT_TOP - 12.0 || ly > h + pad {
        return None;
    }
    let style = RollingYarnStyle::new((lx, ly), vis.spin_rad)
        .with_velocity(vis.normalized_vx())
        .with_bounce(vis.bounce_squash, vis.bounce_height);
    Some(scene::YarnOverlay { style })
}

/// 直接消费内核 `World::ambient_mood_state(now)`，将全天候 4 种氛围状态映射为场景安全区粒子叠加参数。
pub(super) fn ambient_overlay_from_world(
    world: &World,
    now: MonoMs,
) -> Option<scene::AmbientOverlay> {
    world
        .ambient_mood_state(now)
        .and_then(ambient_overlay_from_state)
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
        AmbientMoodKind::NightMoon => (AmbientKind::NightMoon, 5.2, (150.0, 38.0)),
        AmbientMoodKind::MorningGlow => (AmbientKind::MorningGlow, 4.4, (146.0, 44.0)),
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

/// 汇总晒太阳、猫抓板木屑、地面肉垫爪印、暖绒猫窝、桌面小水碗、呼吸引导光环、专注弧与桌面绿植叠层。
pub(super) fn extended_activity_overlay_from_world(
    world: &World,
    rig: &RigPose,
    now: MonoMs,
    scale: f32,
) -> Option<scene::ExtendedActivityOverlay> {
    let sunbath = world
        .sunbath_active()
        .then(|| sunbath_overlay_from_intensity(world.sunbath_intensity(), now))
        .flatten();
    let scratch = scratch_overlay_from_world(world, rig, now);
    let pawprints = pawprints_overlay_from_world(world, now);
    let cozy_nest = cozy_nest_overlay_from_world(world, now, scale);
    let water_bowl = water_bowl_overlay_from_world(world);
    let breathing_aura = breathing_aura_overlay_from_world(world);
    let focus_ring = focus_ring_overlay_from_world(world, now);
    let desk_plant = desk_plant_overlay_from_world(world);
    (sunbath.is_some()
        || scratch.is_some()
        || pawprints.is_some()
        || cozy_nest.is_some()
        || water_bowl.is_some()
        || breathing_aura.is_some()
        || focus_ring.is_some()
        || desk_plant.is_some())
    .then_some(scene::ExtendedActivityOverlay {
        sunbath,
        scratch,
        pawprints,
        cozy_nest,
        water_bowl,
        breathing_aura,
        focus_ring,
        desk_plant,
    })
}

fn sunbath_overlay_from_intensity(raw_intensity: f32, now: MonoMs) -> Option<SunbathGlowStyle> {
    if !raw_intensity.is_finite() {
        return None;
    }
    let intensity = raw_intensity.clamp(0.0, 1.0);
    if intensity <= 0.005 {
        return None;
    }
    let phase = ((now.0 as f32 / 1000.0) / 5.4).rem_euclid(1.0);
    Some(SunbathGlowStyle::new(phase).with_intensity(intensity * 0.88))
}

fn scratch_overlay_from_world(
    world: &World,
    rig: &RigPose,
    now: MonoMs,
) -> Option<ScratchSparksStyle> {
    if world.do_not_disturb() || world.cover_phase() != CoverPhase::Off {
        return None;
    }
    let prop_progress = rig
        .effective_stage_prop()
        .and_then(|p| match (p.kind, p.phase) {
            (PropKind::ScratchPost, PropPhase::Active(progress)) if progress.is_finite() => {
                Some((progress * 3.5).rem_euclid(1.0))
            }
            _ => None,
        });
    let phase = prop_progress.or_else(|| {
        world
            .scratch_break_active()
            .then(|| ((now.0 as f32 / 1000.0) / 0.65).rem_euclid(1.0))
    })?;
    let mut style = ScratchSparksStyle::new(phase).with_intensity(0.86);
    if rig.facing_scale < 0.0 {
        style.origin_pt.0 = 50.0;
    }
    Some(style)
}

/// 消费 `World::pawprints_visual_state(now)`，将地面「踩踩肉垫印」映射为场景安全区叠层。
fn pawprints_overlay_from_world(world: &World, now: MonoMs) -> Option<scene::PawprintsOverlay> {
    if world.do_not_disturb() || world.cover_phase() != CoverPhase::Off {
        return None;
    }
    pawprints_overlay_from_state(world.pawprints_visual_state(now))
}

fn pawprints_overlay_from_state(state: PawprintsVisualState) -> Option<scene::PawprintsOverlay> {
    if !state.active || !state.progress.is_finite() || state.progress < 0.0 || state.progress >= 1.0
    {
        return None;
    }
    let palette = if state.warm_pink {
        PawprintPalette::WarmPink
    } else {
        PawprintPalette::WarmBrown
    };
    let anchor = if state.facing_left {
        (88.0, 114.0)
    } else {
        (104.0, 114.0)
    };
    let style = PawprintsStyle::new(state.progress)
        .with_palette(palette)
        .with_anchor(anchor);
    Some(scene::PawprintsOverlay { style })
}

/// 消费 `World::nest_status()`，将桌面暖绒猫窝（空窝或蜷睡包裹态）映射为前后双层叠层。
fn cozy_nest_overlay_from_world(
    world: &World,
    now: MonoMs,
    scale: f32,
) -> Option<scene::CozyNestOverlay> {
    if world.cover_phase() != CoverPhase::Off {
        return None;
    }
    cozy_nest_overlay_from_status(world.nest_status(), world.pos, now, scale)
}

fn cozy_nest_overlay_from_status(
    status: NestStatus,
    win_pos: Point,
    now: MonoMs,
    scale: f32,
) -> Option<scene::CozyNestOverlay> {
    if !status.placed || !status.cozy_progress.is_finite() {
        return None;
    }
    let breath = ((now.0 as f32 / 1000.0) / 4.8).rem_euclid(1.0);
    if status.occupied {
        let cozy = status.cozy_progress.clamp(0.0, 1.0);
        let style = CozyNestStyle::new()
            .with_occupied(true)
            .with_intensity(0.75 + 0.25 * cozy)
            .with_breath(breath);
        return Some(scene::CozyNestOverlay { style });
    }
    let s = safe_scale(scale);
    let dx = (status.anchor_x.saturating_sub(win_pos.x)) as f32 / s;
    if !dx.is_finite() || dx.abs() > 48.0 {
        return None;
    }
    let style = CozyNestStyle::new()
        .with_occupied(false)
        .with_center(((96.0 + dx).clamp(52.0, 140.0), 140.0));
    Some(scene::CozyNestOverlay { style })
}

/// 消费 `World::water_bowl_snapshot()`，将桌面小水碗互动状态映射为场景叠加参数。
fn water_bowl_overlay_from_world(world: &World) -> Option<scene::WaterBowlOverlay> {
    if world.do_not_disturb() || world.cover_phase() != CoverPhase::Off {
        return None;
    }
    water_bowl_overlay_from_snapshot(world.water_bowl_snapshot())
}

fn water_bowl_overlay_from_snapshot(snap: WaterBowlSnapshot) -> Option<scene::WaterBowlOverlay> {
    if !snap.active {
        return None;
    }
    let phase = match snap.phase {
        WaterBowlPhase::Hidden => return None,
        WaterBowlPhase::Approaching => scene::WaterBowlVisualPhase::Approaching,
        WaterBowlPhase::Lapping => scene::WaterBowlVisualPhase::Lapping,
        WaterBowlPhase::Praising => scene::WaterBowlVisualPhase::Praising,
    };
    let (dx, dy) = snap.bowl_offset_px;
    if !dx.is_finite() || !dy.is_finite() || !snap.ripple_phase.is_finite() {
        return None;
    }
    let offset = (dx.clamp(-52.0, 52.0), dy.clamp(-24.0, 14.0));
    let ripple = snap.ripple_phase.rem_euclid(1.0);
    Some(scene::WaterBowlOverlay::new(phase, offset, ripple))
}

/// 消费 `World::breathing_snapshot()`，将呼吸引导状态映射为猫身后柔和光环（勿扰或遮盖时静默）。
fn breathing_aura_overlay_from_world(world: &World) -> Option<scene::BreathingAuraOverlay> {
    if world.do_not_disturb() || world.cover_phase() != CoverPhase::Off {
        return None;
    }
    breathing_aura_overlay_from_snapshot(world.breathing_snapshot())
}

fn breathing_aura_overlay_from_snapshot(
    snap: BreathingSnapshot,
) -> Option<scene::BreathingAuraOverlay> {
    if !snap.active || !snap.phase_progress.is_finite() {
        return None;
    }
    let phase = match snap.phase {
        BreathingPhase::Inhale => scene::BreathingAuraPhase::Inhale,
        BreathingPhase::HoldIn => scene::BreathingAuraPhase::HoldIn,
        BreathingPhase::Exhale => scene::BreathingAuraPhase::Exhale,
        BreathingPhase::HoldOut => scene::BreathingAuraPhase::HoldOut,
    };
    Some(scene::BreathingAuraOverlay::new(
        phase,
        snap.phase_progress.clamp(0.0, 1.0),
    ))
}

/// 消费 `World::plant_snapshot()`，将桌面小花盆五阶段成长与浇水脉动映射为场景叠加参数（勿扰或遮盖时静默）。
fn desk_plant_overlay_from_world(world: &World) -> Option<scene::DeskPlantOverlay> {
    if world.do_not_disturb() || world.cover_phase() != CoverPhase::Off {
        return None;
    }
    desk_plant_overlay_from_snapshot(world.plant_snapshot())
}

fn desk_plant_overlay_from_snapshot(snap: PlantSnapshot) -> Option<scene::DeskPlantOverlay> {
    if !snap.active
        || !snap.anchor_offset_px.0.is_finite()
        || !snap.anchor_offset_px.1.is_finite()
        || !snap.sway_phase.is_finite()
        || !snap.watered_pulse.is_finite()
    {
        return None;
    }
    let stage = match snap.stage {
        PlantStage::Seedling => scene::DeskPlantVisualStage::Seedling,
        PlantStage::Sprout => scene::DeskPlantVisualStage::Sprout,
        PlantStage::Leafy => scene::DeskPlantVisualStage::Leafy,
        PlantStage::Budding => scene::DeskPlantVisualStage::Budding,
        PlantStage::Blooming => scene::DeskPlantVisualStage::Blooming,
    };
    let offset = (
        snap.anchor_offset_px.0.clamp(-62.0, 62.0),
        snap.anchor_offset_px.1.clamp(-22.0, 12.0),
    );
    Some(
        scene::DeskPlantOverlay::new(stage, offset)
            .with_sway(snap.sway_phase.rem_euclid(1.0))
            .with_watered_pulse(snap.watered_pulse.clamp(0.0, 1.0)),
    )
}

/// 消费 `World::pomodoro_status(now)`，将运行中的番茄钟进度映射为右上安全角标。
fn focus_ring_overlay_from_world(world: &World, now: MonoMs) -> Option<scene::FocusRingOverlay> {
    if world.do_not_disturb() || world.cover_phase() != CoverPhase::Off {
        return None;
    }
    focus_ring_overlay_from_status(world.pomodoro_status(now))
}

fn focus_ring_overlay_from_status(status: PomodoroStatus) -> Option<scene::FocusRingOverlay> {
    let (mode, total_ms) = match status.phase {
        PomodoroPhase::Idle => return None,
        PomodoroPhase::Focus => (scene::FocusRingMode::Focus, status.config.focus_ms()),
        PomodoroPhase::Break => (scene::FocusRingMode::Break, status.config.break_ms()),
    };
    if total_ms == 0 {
        return None;
    }
    let elapsed_ms = total_ms.saturating_sub(status.remaining_ms);
    let progress = (elapsed_ms as f32 / total_ms as f32).clamp(0.0, 1.0);
    Some(scene::FocusRingOverlay::new(mode, progress))
}

/// 将 `World::laser_visual_state()` 的屏幕逻辑坐标换算为 `192×288` 整窗逻辑画布叠加参数。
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

    let dot = if vis.active {
        vis.dot.and_then(|(gx, gy)| {
            let pos = (gx - win_lx, gy - win_ly);
            let trail_from = vis
                .trail
                .iter()
                .find(|pt| pt.alpha > 0.05 && (pt.x - gx).hypot(pt.y - gy) >= 1.5)
                .map(|pt| (pt.x - win_lx, pt.y - win_ly));
            if !in_view(pos) && !trail_from.is_some_and(in_view) {
                return None;
            }
            let mut style = LaserDotStyle::new(pos);
            if let Some(from) = trail_from {
                style = style.with_trail(from);
            }
            Some(style)
        })
    } else {
        None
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

    (dot.is_some() || dust.is_some()).then_some(scene::LaserOverlay { dot, dust })
}

#[cfg(test)]
#[path = "render_overlays_plant_tests.rs"]
mod plant_tests;
#[cfg(test)]
#[path = "render_overlays_tests.rs"]
mod tests;
