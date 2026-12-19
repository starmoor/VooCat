//! 「钻纸箱躲猫猫」控制协议解析与执行（`sim-peek-box start|swat|pop|stop|status`）。

use serde_json::{Value, json};
use whisker_core::event::{Event, PeekBoxCommand};

use super::{App, Control, error, feed_all};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::runtime) enum PeekBoxAction {
    Start,
    Swat,
    Pop,
    Stop,
    Status,
}

pub(super) fn parse(value: &Value) -> Result<Control, String> {
    let action = match value.get("action").and_then(Value::as_str) {
        Some("start") => PeekBoxAction::Start,
        Some("swat") => PeekBoxAction::Swat,
        Some("pop") => PeekBoxAction::Pop,
        Some("stop") => PeekBoxAction::Stop,
        Some("status") => PeekBoxAction::Status,
        other => return Err(format!("sim-peek-box 的 action 不认识：{other:?}")),
    };
    Ok(Control::SimPeekBox(action))
}

pub(super) fn status_json(app: &App) -> Value {
    let status = app.world.peek_box_status();
    json!({
        "active": status.active,
        "stage": status.stage_label(),
        "swat_count": status.swat_count,
        "remaining_ms": status.remaining_ms,
        "elapsed_ms": status.elapsed_ms,
    })
}

pub(super) fn handle(app: &mut App, action: PeekBoxAction) -> Value {
    let cmd = match action {
        PeekBoxAction::Start => Some(PeekBoxCommand::Start),
        PeekBoxAction::Swat => Some(PeekBoxCommand::Swat),
        PeekBoxAction::Pop => Some(PeekBoxCommand::Pop),
        PeekBoxAction::Stop => Some(PeekBoxCommand::Stop),
        PeekBoxAction::Status => None,
    };
    if let Some(cmd) = cmd
        && let Err(e) = feed_all(app, Event::PeekBox(cmd))
    {
        return error(&format!("控制纸箱躲猫猫出错：{e}"));
    }
    json!({"ok": true, "peek_box": status_json(app)})
}
