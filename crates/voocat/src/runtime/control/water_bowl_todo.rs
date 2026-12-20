//! 桌面小水碗喝水打卡（`sim-drink`）、今日便签全清庆贺（`sim-todo-clear`）、道具复位（`sim-reset-props`）、呼吸引导（`sim-breathe`）、小花盆（`sim-plant`）与专注里程碑彩蛋（`sim-milestone`）控制面处理。

use serde_json::{Value, json};
use whisker_core::{event::Event, world::MilestoneEggTier};

use super::{App, error, feed_all};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::runtime) enum PlantAction {
    Toggle,
    On,
    Off,
    Water,
}

pub(super) fn drink_json(app: &App) -> Value {
    let wb = app.world.water_bowl_snapshot();
    let ms = app.world.milestone_snapshot();
    json!({
        "phase": wb.phase.as_str(),
        "active": wb.active,
        "elapsed_ms": wb.elapsed_ms,
        "bowl_offset_px": [wb.bowl_offset_px.0, wb.bowl_offset_px.1],
        "ripple_phase": wb.ripple_phase,
        "drinks_today": wb.drinks_today,
        "streak_active": wb.streak_active,
        "drink_checkins": ms.drink_checkins,
    })
}

pub(super) fn handle_drink(app: &mut App) -> Value {
    if let Err(e) = feed_all(app, Event::DrinkTogether) {
        return error(&format!("喝水打卡出错：{e}"));
    }
    json!({
        "ok": true,
        "water_bowl": drink_json(app),
    })
}

pub(super) fn handle_todo_clear(app: &mut App) -> Value {
    if let Err(e) = feed_all(app, Event::TodoAllCleared) {
        return error(&format!("便签全清庆贺出错：{e}"));
    }
    let ms = app.world.milestone_snapshot();
    let paws = app.world.pawprints_visual_state(app.clock.mono());
    json!({
        "ok": true,
        "milestones": {
            "drink_checkins": ms.drink_checkins,
            "todo_clears": ms.todo_clears,
        },
        "pawprints_active": paws.active,
    })
}

pub(super) fn handle_reset_props(app: &mut App) -> Value {
    let snap = app.world.reset_prop_anchors();
    json!({
        "ok": true,
        "anchors": {
            "nest_anchor_x": snap.nest_anchor_x,
            "nest_placed": snap.nest_placed,
            "water_bowl_x": snap.water_bowl_anchor.x,
            "water_bowl_y": snap.water_bowl_anchor.y,
            "plant_x": snap.plant_anchor.x,
            "plant_y": snap.plant_anchor.y,
            "work_area": {
                "x": snap.work_area.x,
                "y": snap.work_area.y,
                "w": snap.work_area.w,
                "h": snap.work_area.h,
            },
        },
    })
}

pub(super) fn breathing_json(app: &App) -> Value {
    let b = app.world.breathing_snapshot();
    json!({
        "active": b.active,
        "phase": b.phase.as_str(),
        "phase_progress": b.phase_progress,
        "remaining_secs": b.remaining_secs,
        "cycle": b.cycle,
        "total_cycles": b.total_cycles,
    })
}

pub(super) fn handle_breathe(app: &mut App, enable: Option<bool>) -> Value {
    if let Err(e) = feed_all(app, Event::ToggleBreathingGuide { enable }) {
        return error(&format!("呼吸引导控制出错：{e}"));
    }
    json!({
        "ok": true,
        "breathing": breathing_json(app),
    })
}

pub(super) fn plant_json(app: &App) -> Value {
    let p = app.world.plant_snapshot();
    json!({
        "active": p.active,
        "stage": p.stage.as_str(),
        "waterings": p.waterings,
        "sway_phase": p.sway_phase,
        "anchor_offset_px": [p.anchor_offset_px.0, p.anchor_offset_px.1],
        "watered_pulse": p.watered_pulse,
    })
}

pub(super) fn handle_plant(app: &mut App, action: PlantAction) -> Value {
    let event = match action {
        PlantAction::Toggle => Event::TogglePlant { enable: None },
        PlantAction::On => Event::TogglePlant { enable: Some(true) },
        PlantAction::Off => Event::TogglePlant {
            enable: Some(false),
        },
        PlantAction::Water => Event::WaterPlant,
    };
    if let Err(e) = feed_all(app, event) {
        return error(&format!("桌面小花盆控制出错：{e}"));
    }
    json!({
        "ok": true,
        "plant": plant_json(app),
    })
}

pub(super) fn milestone_egg_json(app: &App) -> Value {
    let m = app.world.milestone_egg_snapshot();
    let unlocked: Vec<&'static str> = m.unlocked.iter().map(|t| t.as_str()).collect();
    json!({
        "unlocked_count": m.unlocked_count,
        "total_tiers": m.total_tiers,
        "unlocked_mask": m.unlocked_mask,
        "unlocked": unlocked,
        "last_unlocked": m.last_unlocked.map(MilestoneEggTier::as_str),
        "last_title": m.last_unlocked.map(MilestoneEggTier::title),
        "last_catchphrase": m.last_catchphrase,
        "last_micro_action": m.last_micro_action.map(|a| a.as_str()),
    })
}

pub(super) fn handle_milestone_egg(app: &mut App, tier: Option<MilestoneEggTier>) -> Value {
    if let Some(tier) = tier
        && let Err(e) = feed_all(app, Event::PreviewMilestoneEgg { tier })
    {
        return error(&format!("里程碑彩蛋预览出错：{e}"));
    }
    json!({
        "ok": true,
        "milestone_egg": milestone_egg_json(app),
    })
}

pub(super) fn handle_engagement(app: &App) -> Value {
    let snap = app.world.engagement_snapshot();
    let locked = app.world.has_stationary_activity_lock();
    json!({
        "ok": true,
        "has_stationary_activity_lock": locked,
        "engagement": {
            "engagement_willingness": snap.engagement_willingness,
            "playfulness": snap.playfulness,
            "mood_score": snap.mood_score,
            "lively_norm": snap.lively_norm,
            "curious_norm": snap.curious_norm,
            "affectionate_norm": snap.affectionate_norm,
            "hand_play_reaction": snap.hand_play_reaction.as_str(),
            "hand_play_active": snap.hand_play_active,
            "stationary_lock": snap.stationary_lock,
        },
        "emergence": {
            "count": app.world.emergence_count(),
            "last": app.world.emergence_last().map(|k| k.as_str()),
            "cooldown_ms": app.world.emergence_cooldown_ms(),
        },
    })
}
