//! 运行时场景只读叠层映射辅助：将内核激光、氛围、毛线球、微天气、晒太阳、抓板、肉垫爪印、暖绒猫窝与桌面小水碗状态映射为渲染叠加参数。

use whisker_core::{
    behavior::Behavior,
    event::WeatherKind,
    gaze::CoverPhase,
    geom::safe_scale,
    pomodoro::{PomodoroPhase, PomodoroStatus},
    pose::{CAT_TOP, SCENE_SIZE},
    rig::RigPose,
    stage_prop::{PropKind, PropPhase},
    world::{
        AmbientMoodKind, AmbientMoodState, BreathingPhase, BreathingSnapshot, EngagementSnapshot,
        HandPlayReaction, LaserVisualState, NestStatus, PawprintsVisualState, PlantSnapshot,
        PlantStage, WaterBowlPhase, WaterBowlSnapshot, WeatherVisualState, World, YarnVisualState,
    },
};
use whisker_render::{
    cat::{
        AmbientFxStyle, AmbientKind, CozyNestStyle, PawprintPalette, PawprintsStyle,
        PounceDustStyle, ScratchSparksStyle, SunbathGlowStyle, WeatherFxKind, WeatherFxStyle,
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
    // 猫窝外圈半径 66px（阴影半宽约 69.3px），夹紧在 [72, 120] 确保 1x/2x DPI 双侧零裁切
    let style = CozyNestStyle::new()
        .with_occupied(false)
        .with_center(((96.0 + dx).clamp(72.0, 120.0), 140.0));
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
    let clamped_dx = snap.anchor_offset_px.0.clamp(-62.0, 62.0);
    // 避免盆栽落入猫躯干/脸部正中遮挡：中央区域自动轻推至猫脚侧旁，仍留足 2x DPI 边缘安全边距
    let safe_dx = if clamped_dx.abs() < 36.0 {
        if clamped_dx <= 0.0 { -44.0 } else { 44.0 }
    } else {
        clamped_dx
    };
    let offset = (safe_dx, snap.anchor_offset_px.1.clamp(-22.0, 12.0));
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

/// 汇总整窗可选扩展叠层（番茄钟极简读数胶囊与闲置微剧场）。
pub(super) fn scene_overlays_from_world(
    world: &World,
    now: MonoMs,
    settings: &crate::settings::AppSettings,
) -> scene::SceneOverlays {
    let blocked = world.do_not_disturb()
        || world.perception().password_focus
        || world.cover_phase() != CoverPhase::Off
        || world.is_departing();
    let idle_theater = (!blocked)
        .then(|| world.idle_theater_snapshot())
        .flatten()
        .map(|s| {
            use whisker_core::world::WorldIdleTheaterKind as K;
            use whisker_render::cat::{IdleTheaterKind as R, IdleTheaterSpec};
            let kind = match s.kind {
                K::SleepBubble => R::SleepBubble,
                K::TinyBug => R::TinyBug,
            };
            IdleTheaterSpec {
                intensity: s.intensity.clamp(0.0, 1.0),
                ..IdleTheaterSpec::new(kind, s.phase)
            }
        });
    scene::SceneOverlays {
        pomodoro_capsule: super::super::driver::pomodoro_window::pomodoro_capsule_from_world(
            world,
            now,
            settings.moonlight_tint,
        ),
        idle_theater,
    }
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
