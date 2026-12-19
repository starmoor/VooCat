//! 激光红点逗猫控制协议解析与执行（`sim-laser on|off|status`）。

use serde_json::{Value, json};
use whisker_core::event::Event;

use super::{App, Control, error, feed_all};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::runtime) enum LaserAction {
    On,
    Off,
    Status,
}

pub(super) fn parse(value: &Value) -> Result<Control, String> {
    let action = match value.get("action").and_then(Value::as_str) {
        Some("on") => LaserAction::On,
        Some("off") => LaserAction::Off,
        Some("status") => LaserAction::Status,
        other => return Err(format!("sim-laser 的 action 不认识：{other:?}")),
    };
    Ok(Control::SimLaser(action))
}

pub(super) fn status_json(app: &App) -> Value {
    let visual = app.world.laser_visual_state();
    let dot = visual.dot.map(|(x, y)| json!({"x": x, "y": y}));
    let trail: Vec<Value> = visual
        .trail
        .iter()
        .map(|pt| json!({"x": pt.x, "y": pt.y, "alpha": pt.alpha}))
        .collect();
    let landing_dust = visual.landing_dust.map(|d| {
        json!({
            "x": d.x,
            "y": d.y,
            "decay": d.decay,
            "impact": d.impact,
            "hit": d.hit,
        })
    });
    json!({
        "active": visual.active,
        "phase": visual.phase.as_str(),
        "dot": dot,
        "trail": trail,
        "landing_dust": landing_dust,
        "pounce_count": visual.pounce_count,
        "hit_count": visual.hit_count,
        "miss_count": visual.miss_count,
        "stamina": visual.stamina,
        "last_pounce_hit": visual.last_pounce_hit,
    })
}

pub(super) fn handle(app: &mut App, action: LaserAction) -> Value {
    match action {
        LaserAction::On => match feed_all(app, Event::LaserMode(true)) {
            Err(e) => error(&format!("开启激光逗猫出错：{e}")),
            Ok(()) => json!({"ok": true, "laser": status_json(app)}),
        },
        LaserAction::Off => match feed_all(app, Event::LaserMode(false)) {
            Err(e) => error(&format!("关闭激光逗猫出错：{e}")),
            Ok(()) => json!({"ok": true, "laser": status_json(app)}),
        },
        LaserAction::Status => json!({"ok": true, "laser": status_json(app)}),
    }
}
