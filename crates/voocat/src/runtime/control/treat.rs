//! 小鱼干 / 猫条交互投喂控制协议解析与执行（`sim-treat fish|tube|status`）。

use serde_json::{Value, json};
use whisker_core::event::{Event, TreatKind};

use super::{App, Control, error, feed_all};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::runtime) enum TreatAction {
    Fish,
    Tube,
    Status,
}

pub(super) fn parse(value: &Value) -> Result<Control, String> {
    let action = match value.get("action").and_then(Value::as_str) {
        Some("fish") => TreatAction::Fish,
        Some("tube") => TreatAction::Tube,
        Some("status") => TreatAction::Status,
        other => return Err(format!("sim-treat 的 action 不认识：{other:?}")),
    };
    Ok(Control::SimTreat(action))
}

pub(super) fn status_json(app: &App) -> Value {
    let status = app.world.treat_status();
    json!({
        "active": status.active,
        "kind": status.kind_label(),
        "remaining_ms": status.remaining_ms,
        "elapsed_ms": status.elapsed_ms,
        "fed_count": status.fed_count,
    })
}

pub(super) fn handle(app: &mut App, action: TreatAction) -> Value {
    let kind = match action {
        TreatAction::Fish => Some(TreatKind::Fish),
        TreatAction::Tube => Some(TreatKind::Tube),
        TreatAction::Status => None,
    };
    if let Some(kind) = kind
        && let Err(e) = feed_all(app, Event::FeedTreat(kind))
    {
        return error(&format!("投喂零食出错：{e}"));
    }
    json!({"ok": true, "treat": status_json(app)})
}
