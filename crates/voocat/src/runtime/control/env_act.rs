//! 窗台晒太阳与猫抓板解压环境互动控制协议解析与执行处理器（`sim-env`）。

use serde_json::{Value, json};
use whisker_core::event::Event;

use super::{App, Control, error, feed_all};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::runtime) enum EnvAction {
    Sunbath,
    Scratch,
    Stop,
    Status,
}

pub(super) fn parse(value: &Value) -> Result<Control, String> {
    let raw = value
        .get("action")
        .and_then(Value::as_str)
        .unwrap_or("status");
    let action = match raw {
        "sunbath" => EnvAction::Sunbath,
        "scratch" => EnvAction::Scratch,
        "stop" => EnvAction::Stop,
        "status" => EnvAction::Status,
        other => {
            return Err(format!(
                "sim-env 的 action 不认识（应为 sunbath|scratch|stop|status）：{other:?}"
            ));
        }
    };
    Ok(Control::SimEnv(action))
}

pub(super) fn env_json(app: &App) -> Value {
    let s = app.world.env_act_status();
    let m = app.world.milestone_snapshot();
    json!({
        "kind": s.kind.as_str(),
        "sunbath_active": s.sunbath_active,
        "sunbath_intensity": s.sunbath_intensity,
        "scratch_active": s.scratch_active,
        "remaining_ms": s.remaining_ms,
        "sunbath_sessions": s.sunbath_sessions,
        "scratch_sessions": s.scratch_sessions,
        "milestones": {
            "laser_catches": m.laser_catches,
            "peek_box_swats": m.peek_box_swats,
            "treats_fed": m.treats_fed,
            "yarn_bats": m.yarn_bats,
            "purr_sessions": m.purr_sessions,
            "sunbath_sessions": m.sunbath_sessions,
            "scratch_sessions": m.scratch_sessions,
            "pomodoro_completed": m.pomodoro_completed,
        }
    })
}

pub(super) fn handle(app: &mut App, action: EnvAction) -> Value {
    let event = match action {
        EnvAction::Sunbath => Some(Event::Sunbath),
        EnvAction::Scratch => Some(Event::ScratchBreak),
        EnvAction::Stop => Some(Event::StopEnvAct),
        EnvAction::Status => None,
    };
    if let Some(ev) = event
        && let Err(e) = feed_all(app, ev)
    {
        return error(&format!("环境互动控制出错：{e}"));
    }
    json!({
        "ok": true,
        "env": env_json(app),
    })
}
