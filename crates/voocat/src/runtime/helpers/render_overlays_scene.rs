//! 运行时场景活动叠层与整窗扩展叠层映射：汇总晒太阳、抓板、爪印、猫窝、水碗、呼吸光环、专注弧、桌面绿植、番茄钟胶囊与闲置微剧场。

use whisker_core::{
    gaze::CoverPhase,
    geom::safe_scale,
    pomodoro::{PomodoroPhase, PomodoroStatus},
    rig::RigPose,
    stage_prop::{PropKind, PropPhase},
    world::{
        BreathingPhase, BreathingSnapshot, NestStatus, PawprintsVisualState, PlantSnapshot,
        PlantStage, WaterBowlPhase, WaterBowlSnapshot, World,
    },
};
use whisker_render::cat::{
    CozyNestStyle, PawprintPalette, PawprintsStyle, ScratchSparksStyle, SunbathGlowStyle,
};

use super::super::super::*;

/// 汇总晒太阳、猫抓板木屑、地面肉垫爪印、暖绒猫窝、桌面小水碗、呼吸引导光环、专注弧与桌面绿植叠层。
pub(in crate::runtime::helpers) fn extended_activity_overlay_from_world(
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

pub(super) fn sunbath_overlay_from_intensity(
    raw_intensity: f32,
    now: MonoMs,
) -> Option<SunbathGlowStyle> {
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

pub(super) fn pawprints_overlay_from_state(
    state: PawprintsVisualState,
) -> Option<scene::PawprintsOverlay> {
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
pub(super) fn cozy_nest_overlay_from_world(
    world: &World,
    now: MonoMs,
    scale: f32,
) -> Option<scene::CozyNestOverlay> {
    if world.cover_phase() != CoverPhase::Off {
        return None;
    }
    let status = world.nest_status();
    if !status.occupied
        && (matches!(
            world.behavior(),
            whisker_core::behavior::Behavior::Held
                | whisker_core::behavior::Behavior::Drop
                | whisker_core::behavior::Behavior::Jump
        ) || !world.support().is_none_or(|s| s.is_work_floor()))
    {
        return None;
    }
    cozy_nest_overlay_from_status(status, world.pos, now, scale)
}

pub(super) fn cozy_nest_overlay_from_status(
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
pub(super) fn water_bowl_overlay_from_world(world: &World) -> Option<scene::WaterBowlOverlay> {
    if world.do_not_disturb() || world.cover_phase() != CoverPhase::Off {
        return None;
    }
    water_bowl_overlay_from_snapshot(world.water_bowl_snapshot())
}

pub(super) fn water_bowl_overlay_from_snapshot(
    snap: WaterBowlSnapshot,
) -> Option<scene::WaterBowlOverlay> {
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
pub(super) fn breathing_aura_overlay_from_world(
    world: &World,
) -> Option<scene::BreathingAuraOverlay> {
    if world.do_not_disturb() || world.cover_phase() != CoverPhase::Off {
        return None;
    }
    breathing_aura_overlay_from_snapshot(world.breathing_snapshot())
}

pub(super) fn breathing_aura_overlay_from_snapshot(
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
pub(super) fn desk_plant_overlay_from_world(world: &World) -> Option<scene::DeskPlantOverlay> {
    if world.do_not_disturb() || world.cover_phase() != CoverPhase::Off {
        return None;
    }
    desk_plant_overlay_from_snapshot(world.plant_snapshot())
}

pub(super) fn desk_plant_overlay_from_snapshot(
    snap: PlantSnapshot,
) -> Option<scene::DeskPlantOverlay> {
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
pub(super) fn focus_ring_overlay_from_world(
    world: &World,
    now: MonoMs,
) -> Option<scene::FocusRingOverlay> {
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

/// 汇总整窗可选扩展叠层（番茄钟极简读数胶囊、闲置微剧场、专注站岗盾牌、照顾仪式感特效与默认空闲态彩屑/微光）。
pub(in crate::runtime::helpers) fn scene_overlays_from_world(
    world: &World,
    now: MonoMs,
    settings: &crate::settings::AppSettings,
) -> scene::SceneOverlays {
    let idle = whisker_core::world::CelebrationCueState::new();
    scene_overlays_with_celebration_from_world(world, now, settings, &idle)
}

/// 汇总整窗可选扩展叠层并接通外部持有的 `CelebrationCueState` 轻庆祝快照（微光默认空闲，严守静默/隐私/离场门控）。
pub(in crate::runtime::helpers) fn scene_overlays_with_celebration_from_world(
    world: &World,
    now: MonoMs,
    settings: &crate::settings::AppSettings,
    celebration_state: &whisker_core::world::CelebrationCueState,
) -> scene::SceneOverlays {
    let idle_spark = whisker_core::world::MoodSparkCueState::new();
    scene_overlays_with_cues_from_world(world, now, settings, celebration_state, &idle_spark)
}

/// 汇总整窗可选扩展叠层并同时接通 `CelebrationCueState` 与 `MoodSparkCueState` 只读快照（休息提醒默认空闲，严守静默/隐私/离场门控）。
pub(in crate::runtime::helpers) fn scene_overlays_with_cues_from_world(
    world: &World,
    now: MonoMs,
    settings: &crate::settings::AppSettings,
    celebration_state: &whisker_core::world::CelebrationCueState,
    mood_spark_state: &whisker_core::world::MoodSparkCueState,
) -> scene::SceneOverlays {
    let idle_rest = whisker_core::world::RestCueState::new();
    scene_overlays_with_all_cues_from_world(
        world,
        now,
        settings,
        celebration_state,
        mood_spark_state,
        &idle_rest,
    )
}

/// 汇总整窗可选扩展叠层并同时接通 `CelebrationCueState`、`MoodSparkCueState` 与 `RestCueState` 只读快照（晨间微光默认空闲，严守静默/隐私/离场门控）。
pub(in crate::runtime::helpers) fn scene_overlays_with_all_cues_from_world(
    world: &World,
    now: MonoMs,
    settings: &crate::settings::AppSettings,
    celebration_state: &whisker_core::world::CelebrationCueState,
    mood_spark_state: &whisker_core::world::MoodSparkCueState,
    rest_state: &whisker_core::world::RestCueState,
) -> scene::SceneOverlays {
    let idle_morning = whisker_core::world::MorningCueState::new();
    scene_overlays_with_morning_and_all_cues_from_world(
        world,
        now,
        settings,
        celebration_state,
        mood_spark_state,
        rest_state,
        &idle_morning,
    )
}

/// 汇总整窗可选扩展叠层并同时接通 `CelebrationCueState`、`MoodSparkCueState`、`RestCueState` 与 `MorningCueState` 只读快照（严守静默/隐私/离场门控）。
pub(in crate::runtime::helpers) fn scene_overlays_with_morning_and_all_cues_from_world(
    world: &World,
    now: MonoMs,
    settings: &crate::settings::AppSettings,
    celebration_state: &whisker_core::world::CelebrationCueState,
    mood_spark_state: &whisker_core::world::MoodSparkCueState,
    rest_state: &whisker_core::world::RestCueState,
    morning_state: &whisker_core::world::MorningCueState,
) -> scene::SceneOverlays {
    let blocked = world.do_not_disturb()
        || world.perception().password_focus
        || world.cover_phase() != CoverPhase::Off
        || world.is_departing();
    if blocked {
        return scene::SceneOverlays {
            pomodoro_capsule: None,
            idle_theater: None,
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
        };
    }
    let idle_theater = world.idle_theater_snapshot().map(|s| {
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
    let focus_guard = world.pomodoro_status(now).quiet_focus.then(|| {
        let pulse_phase = ((now.0 as f32 / 1000.0) / 4.2).rem_euclid(1.0);
        scene::FocusGuardSpec::new(pulse_phase).with_dark_mode(settings.moonlight_tint)
    });
    let ritual_fx = world.ritual_cue_snapshot().map(|s| {
        use whisker_core::world::RitualCueKind as K;
        use whisker_render::cat::{RitualFxKind as R, RitualFxSpec};
        let kind = match s.kind {
            K::BathShake => R::BathShake,
            K::TowelRub => R::TowelRub,
            K::CravingPeek => R::CravingPeek,
        };
        RitualFxSpec::new(kind, s.phase).with_intensity(s.intensity)
    });
    let celebration = world.celebration_cue_snapshot(celebration_state).map(|s| {
        whisker_render::cat::CelebrationFxSpec::new(s.phase, s.seed).with_intensity(s.intensity)
    });
    let mood_spark = world.mood_spark_cue_snapshot(mood_spark_state).map(|s| {
        use whisker_core::world::MoodSparkCueKind as K;
        use whisker_render::cat::{MoodSparkKind as R, MoodSparkSpec};
        let kind = match s.kind {
            K::Greeting => R::Greeting,
            K::Affection => R::Affection,
            K::Whimper => R::Whimper,
            K::Playful => R::Playful,
        };
        MoodSparkSpec::new(kind, s.phase).with_intensity(s.intensity)
    });
    let (wind_down_glow, night_lamp) = match world.wind_down_visual_snapshot() {
        Some(s) => {
            use whisker_core::world::WindDownVisualMode as M;
            use whisker_render::cat::{NightLampSpec, WindDownGlowMode as R, WindDownGlowSpec};
            let (mode, lamp) = match s.mode {
                M::Nap => (R::Nap, None),
                M::Goodnight => (
                    R::Goodnight,
                    (s.night_lamp_intensity > 0.0).then(|| {
                        NightLampSpec::new(s.phase).with_intensity(s.night_lamp_intensity)
                    }),
                ),
            };
            (
                Some(WindDownGlowSpec::new(mode, s.phase).with_intensity(s.intensity)),
                lamp,
            )
        }
        None => (None, None),
    };
    let (rest_cup, stretch_arc) = match world.rest_cue_snapshot(rest_state) {
        Some(s) => {
            use whisker_core::world::RestCueKind as K;
            use whisker_render::cat::{RestCupSpec, StretchArcSpec};
            match s.kind {
                K::WaterCup => (
                    Some(RestCupSpec::new(s.phase).with_intensity(s.intensity)),
                    None,
                ),
                K::StretchArc => (
                    None,
                    Some(StretchArcSpec::new(s.phase).with_intensity(s.intensity)),
                ),
            }
        }
        None => (None, None),
    };
    let (dew_drop, morning_sun) = match world.morning_cue_snapshot(morning_state) {
        Some(s) => {
            use whisker_core::world::MorningCueKind as K;
            use whisker_render::cat::{DewDropSpec, MorningSunSpec};
            match s.kind {
                K::MorningSun => (
                    None,
                    Some(MorningSunSpec::new(s.phase).with_intensity(s.intensity)),
                ),
                K::DewDrop => (
                    Some(DewDropSpec::new(s.phase).with_intensity(s.intensity)),
                    None,
                ),
            }
        }
        None => (None, None),
    };
    scene::SceneOverlays {
        pomodoro_capsule: super::super::super::driver::pomodoro_window::pomodoro_capsule_from_world(
            world,
            now,
            settings.moonlight_tint,
        ),
        idle_theater,
        focus_guard,
        ritual_fx,
        celebration,
        mood_spark,
        wind_down_glow,
        night_lamp,
        rest_cup,
        stretch_arc,
        dew_drop,
        morning_sun,
    }
}
