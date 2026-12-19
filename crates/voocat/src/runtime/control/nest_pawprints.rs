//! 桌面猫窝小基地（`sim-nest`）与踩踩肉垫印（`sim-pawprints`）控制协议解析与执行处理器。

use serde_json::{Value, json};
use whisker_core::event::Event;

use super::{App, Control, error, feed_all};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::runtime) enum NestAction {
    Place(Option<i32>),
    Remove,
    Nap,
    Status,
}

pub(super) fn parse_nest(value: &Value) -> Result<Control, String> {
    let raw = value
        .get("action")
        .and_then(Value::as_str)
        .unwrap_or("status");
    let action = match raw {
        "place" => {
            let x = match value.get("x") {
                None | Some(Value::Null) => None,
                Some(v) => {
                    let n = v.as_i64().ok_or("sim-nest 的 x 必须是整数")?;
                    Some(i32::try_from(n).map_err(|_| format!("sim-nest 的 x 超出范围：{n}"))?)
                }
            };
            NestAction::Place(x)
        }
        "remove" => NestAction::Remove,
        "nap" => NestAction::Nap,
        "status" => NestAction::Status,
        other => {
            return Err(format!(
                "sim-nest 的 action 不认识（应为 place|remove|nap|status）：{other:?}"
            ));
        }
    };
    Ok(Control::SimNest(action))
}

pub(super) fn nest_json(app: &App) -> Value {
    let s = app.world.nest_status();
    json!({
        "placed": s.placed,
        "anchor_x": s.anchor_x,
        "occupied": s.occupied,
        "cozy_progress": s.cozy_progress,
    })
}

pub(super) fn handle_nest(app: &mut App, action: NestAction) -> Value {
    let event = match action {
        NestAction::Place(x) => Some(Event::PlaceNest(x)),
        NestAction::Remove => Some(Event::RemoveNest),
        NestAction::Nap => Some(Event::NapInNest),
        NestAction::Status => None,
    };
    if let Some(ev) = event
        && let Err(e) = feed_all(app, ev)
    {
        return error(&format!("桌面猫窝控制出错：{e}"));
    }
    json!({
        "ok": true,
        "nest": nest_json(app),
    })
}

pub(super) fn pawprints_json(app: &App) -> Value {
    let now = app.clock.mono();
    let s = app.world.pawprints_visual_state(now);
    json!({
        "active": s.active,
        "progress": s.progress,
        "facing_left": s.facing_left,
        "warm_pink": s.warm_pink,
        "trigger_count": app.world.pawprints_trigger_count(),
    })
}

pub(super) fn handle_pawprints(app: &mut App) -> Value {
    if let Err(e) = feed_all(app, Event::Pawprints) {
        return error(&format!("踩踩肉垫印触发出错：{e}"));
    }
    json!({
        "ok": true,
        "pawprints": pawprints_json(app),
    })
}
