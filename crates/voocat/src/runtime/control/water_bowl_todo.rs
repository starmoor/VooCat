//! 桌面小水碗喝水打卡（`sim-drink`）、今日便签全清庆贺（`sim-todo-clear`）、道具复位（`sim-reset-props`）与呼吸引导（`sim-breathe`）控制面处理。

use serde_json::{Value, json};
use whisker_core::event::Event;

use super::{App, error, feed_all};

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
