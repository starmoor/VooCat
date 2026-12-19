//! 桌面微天气氛围控制协议解析与执行处理器（`sim-weather`）。

use serde_json::{Value, json};
use whisker_core::event::{Event, WeatherKind};

use super::{App, Control, error, feed_all};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::runtime) enum WeatherAction {
    Set(WeatherKind),
    Status,
}

pub(super) fn parse(value: &Value) -> Result<Control, String> {
    let raw = value
        .get("action")
        .and_then(Value::as_str)
        .unwrap_or("status");
    let action = match raw {
        "status" => WeatherAction::Status,
        other => WeatherKind::parse(other)
            .map(WeatherAction::Set)
            .ok_or_else(|| {
                format!("sim-weather 的 action 不认识（应为 clear|sunbeam|rain|snow|leaves|status）：{other:?}")
            })?,
    };
    Ok(Control::SimWeather(action))
}

pub(super) fn weather_json(app: &App) -> Value {
    let now = app.clock.mono();
    let kind = app.world.weather_kind();
    let suppressed = app.world.weather_suppressed();
    match app.world.weather_visual_state(now) {
        Some(v) => json!({
            "kind": v.kind.as_str(),
            "active": true,
            "intensity": v.intensity,
            "phase_secs": v.phase_secs,
            "suppressed": suppressed,
            "reaction_count": app.world.weather_reaction_count(),
        }),
        None => json!({
            "kind": kind.as_str(),
            "active": false,
            "intensity": 0.0,
            "phase_secs": 0.0,
            "suppressed": suppressed,
            "reaction_count": app.world.weather_reaction_count(),
        }),
    }
}

pub(super) fn handle(app: &mut App, action: WeatherAction) -> Value {
    if let WeatherAction::Set(kind) = action
        && let Err(e) = feed_all(app, Event::Weather(kind))
    {
        return error(&format!("微天气切换出错：{e}"));
    }
    json!({
        "ok": true,
        "weather": weather_json(app),
    })
}
