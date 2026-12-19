//! 多猫同屏互动小剧场（`sim-skit`）控制协议解析与执行处理器。

use serde_json::{Value, json};
use whisker_core::event::{Event, PeerSkitKind};

use super::{App, Control, error, feed_all};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::runtime) enum SkitAction {
    Trigger(PeerSkitKind),
    Status,
}

pub(super) fn parse(value: &Value) -> Result<Control, String> {
    let raw = value
        .get("action")
        .and_then(Value::as_str)
        .unwrap_or("status");
    let action = match raw {
        "status" => SkitAction::Status,
        other => match PeerSkitKind::parse(other) {
            Some(kind) => SkitAction::Trigger(kind),
            None => {
                return Err(format!(
                    "sim-skit 的 action 不认识（应为 blink|yarn|nuzzle|status）：{other:?}"
                ));
            }
        },
    };
    Ok(Control::SimSkit(action))
}

pub(super) fn skit_json(app: &App) -> Value {
    let s = app.world.peer_skit_status();
    json!({
        "active": s.active,
        "kind": s.kind_label(),
        "peer_id": s.peer_id,
        "remaining_ms": s.remaining_ms,
        "completed_count": s.completed_count,
    })
}

pub(super) fn handle(app: &mut App, action: SkitAction) -> Value {
    if let SkitAction::Trigger(kind) = action
        && let Err(e) = feed_all(app, Event::PeerSkit(kind))
    {
        return error(&format!("多猫小剧场触发出错：{e}"));
    }
    json!({
        "ok": true,
        "skit": skit_json(app),
    })
}
