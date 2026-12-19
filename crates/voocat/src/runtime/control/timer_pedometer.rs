//! 快捷喝水歇眼倒计时（`sim-timer`）与每日猫步计步器（`sim-pedometer`）控制协议解析与执行处理器。

use serde_json::{Value, json};
use whisker_core::{
    event::Event,
    world::{QUICK_TIMER_MAX_MINUTES, QUICK_TIMER_MIN_MINUTES},
};

use super::{App, Control, error, feed_all};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::runtime) enum TimerAction {
    Start { minutes: u16, label: String },
    Cancel,
    Status,
}

pub(super) fn parse_timer(value: &Value) -> Result<Control, String> {
    let raw = value
        .get("action")
        .and_then(Value::as_str)
        .unwrap_or("status");
    let action = match raw {
        "start" => {
            let mins = value
                .get("minutes")
                .and_then(Value::as_u64)
                .ok_or("sim-timer start 需要正整数 minutes")?;
            let minutes = u16::try_from(mins).map_err(|_| {
                format!(
                    "sim-timer 的 minutes 超出范围（应为 {QUICK_TIMER_MIN_MINUTES}..={QUICK_TIMER_MAX_MINUTES}）：{mins}"
                )
            })?;
            if !(QUICK_TIMER_MIN_MINUTES..=QUICK_TIMER_MAX_MINUTES).contains(&minutes) {
                return Err(format!(
                    "sim-timer 的 minutes 必须在 {QUICK_TIMER_MIN_MINUTES}..={QUICK_TIMER_MAX_MINUTES} 之间：{minutes}"
                ));
            }
            let label = match value.get("label") {
                None | Some(Value::Null) => String::new(),
                Some(v) => v
                    .as_str()
                    .ok_or("sim-timer 的 label 必须是字符串")?
                    .to_string(),
            };
            TimerAction::Start { minutes, label }
        }
        "cancel" => TimerAction::Cancel,
        "status" => TimerAction::Status,
        other => {
            return Err(format!(
                "sim-timer 的 action 不认识（应为 start|cancel|status）：{other:?}"
            ));
        }
    };
    Ok(Control::SimTimer(action))
}

pub(super) fn timer_json(app: &App) -> Value {
    let s = app.world.quick_timer_status(app.clock.mono());
    json!({
        "active": s.active,
        "remaining_ms": s.remaining_ms,
        "total_ms": s.total_ms,
        "label": s.label,
        "completed_count": s.completed_count,
    })
}

pub(super) fn handle_timer(app: &mut App, action: TimerAction) -> Value {
    let event = match action {
        TimerAction::Start { minutes, label } => Some(Event::StartQuickTimer { minutes, label }),
        TimerAction::Cancel => Some(Event::CancelQuickTimer),
        TimerAction::Status => None,
    };
    if let Some(ev) = event
        && let Err(e) = feed_all(app, ev)
    {
        return error(&format!("快捷倒计时控制出错：{e}"));
    }
    json!({
        "ok": true,
        "timer": timer_json(app),
    })
}

pub(super) fn handle_pedometer(app: &App) -> Value {
    let p = app.world.pedometer_snapshot();
    json!({
        "ok": true,
        "pedometer": {
            "steps_today": p.steps_today,
            "window_jumps_today": p.window_jumps_today,
            "distance_px_today": p.distance_px_today,
        }
    })
}
