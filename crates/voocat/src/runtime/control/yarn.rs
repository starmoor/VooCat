//! 可拨动桌面毛线球控制协议解析与执行（`sim-yarn spawn|flick|stop|status [--vx <值>]`）。

use serde_json::{Value, json};
use whisker_core::{
    event::{Event, YarnCommand},
    world::YARN_DEFAULT_FLICK_VX,
};

use super::{App, Control, error, feed_all};

#[derive(Debug, Clone, Copy, PartialEq)]
pub(in crate::runtime) enum YarnAction {
    Spawn,
    Flick { vx: Option<f32> },
    Stop,
    Status,
}

pub(super) fn parse(value: &Value) -> Result<Control, String> {
    let action = match value.get("action").and_then(Value::as_str) {
        Some("spawn") => YarnAction::Spawn,
        Some("flick") => {
            let vx = match value.get("vx") {
                None | Some(Value::Null) => None,
                Some(v) => {
                    let raw = v.as_f64().ok_or("sim-yarn 的 vx 必须是有限数字")?;
                    if !raw.is_finite() {
                        return Err("sim-yarn 的 vx 必须是有限数字".into());
                    }
                    Some(raw as f32)
                }
            };
            YarnAction::Flick { vx }
        }
        Some("stop") => YarnAction::Stop,
        Some("status") => YarnAction::Status,
        other => return Err(format!("sim-yarn 的 action 不认识：{other:?}")),
    };
    Ok(Control::SimYarn(action))
}

pub(super) fn status_json(app: &App) -> Value {
    match app.world.yarn_visual_state() {
        Some(s) => json!({
            "active": s.active,
            "x": s.x,
            "y": s.y,
            "vx": s.vx,
            "spin_rad": s.spin_rad,
            "bounce_height": s.bounce_height,
            "bounce_squash": s.bounce_squash,
            "bat_count": s.bat_count,
            "bounce_count": s.bounce_count,
        }),
        None => json!({
            "active": false,
            "x": 0.0,
            "y": 0.0,
            "vx": 0.0,
            "spin_rad": 0.0,
            "bounce_height": 0.0,
            "bounce_squash": 0.0,
            "bat_count": 0,
            "bounce_count": 0,
        }),
    }
}

pub(super) fn handle(app: &mut App, action: YarnAction) -> Value {
    let cmd = match action {
        YarnAction::Spawn => Some(YarnCommand::Spawn),
        YarnAction::Flick { vx } => Some(YarnCommand::Flick {
            vx: vx.unwrap_or(YARN_DEFAULT_FLICK_VX),
        }),
        YarnAction::Stop => Some(YarnCommand::Stop),
        YarnAction::Status => None,
    };
    if let Some(cmd) = cmd
        && let Err(e) = feed_all(app, Event::YarnBall(cmd))
    {
        return error(&format!("控制毛线球出错：{e}"));
    }
    json!({"ok": true, "yarn": status_json(app)})
}
