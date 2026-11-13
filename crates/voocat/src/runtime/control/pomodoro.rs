//! 番茄钟控制协议解析、执行与状态 JSON 序列化。

use serde_json::{Value, json};
use whisker_core::{
    event::Event,
    pomodoro::{MAX_MINUTES, MIN_MINUTES, PomodoroCommand, PomodoroConfig, PomodoroPreset},
};

use super::{App, Control, error, feed_all};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::runtime) enum PomodoroAction {
    Start(PomodoroConfig),
    Pause,
    Resume,
    Skip,
    Stop,
    Status,
}

/// 为 `status --json` 附加 `pomodoro` 状态字段。
pub(super) fn status_with_pomodoro(app: &App) -> Value {
    let mut reply = crate::runtime::status::status(app);
    reply["pomodoro"] = status_json(app);
    reply
}

/// 将运行中实例的番茄钟状态序列化为统一 JSON 对象（同时供 `status --json` 与 `pomodoro` 控制回复复用）。
pub(super) fn status_json(app: &App) -> Value {
    let s = app.world.pomodoro_status(app.clock.mono());
    json!({
        "phase": s.phase.as_str(),
        "paused": s.paused,
        "cycle": s.cycle,
        "completed_cycles": s.completed_cycles,
        "remaining_ms": s.remaining_ms,
        "remaining_label": s.remaining_label,
        "quiet_focus": s.quiet_focus,
    })
}

fn parse_minutes(value: &Value, field: &str) -> Result<Option<u16>, String> {
    match value.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => {
            let n = v
                .as_u64()
                .and_then(|raw| u16::try_from(raw).ok())
                .ok_or_else(|| {
                    format!("pomodoro 的 {field} 必须是 {MIN_MINUTES}..={MAX_MINUTES} 的整数分钟")
                })?;
            if !(MIN_MINUTES..=MAX_MINUTES).contains(&n) {
                return Err(format!(
                    "pomodoro 的 {field} 必须在 {MIN_MINUTES}..={MAX_MINUTES} 分钟之间：{n}"
                ));
            }
            Ok(Some(n))
        }
    }
}

pub(super) fn parse(value: &Value) -> Result<Control, String> {
    let raw_action = value
        .get("action")
        .and_then(Value::as_str)
        .ok_or("pomodoro 需要 action（start|pause|resume|skip|stop|status）")?;
    let action = match raw_action {
        "start" => {
            let preset = match value.get("preset") {
                None | Some(Value::Null) => None,
                Some(v) => Some(v.as_str().ok_or("pomodoro 的 preset 必须是字符串")?),
            };
            let focus = parse_minutes(value, "focus_mins")?;
            let brk = parse_minutes(value, "break_mins")?;
            if preset.is_some() && (focus.is_some() || brk.is_some()) {
                return Err("pomodoro 的 preset 不能与 focus_mins/break_mins 同时指定".into());
            }
            let config = match (preset, focus, brk) {
                (Some("25/5"), None, None) | (None, None, None) => {
                    PomodoroPreset::Classic.to_config()
                }
                (Some("50/10"), None, None) => PomodoroPreset::Deep.to_config(),
                (Some(other), None, None) => {
                    return Err(format!(
                        "pomodoro 的 preset 仅支持 25/5 或 50/10：{other:?}"
                    ));
                }
                (None, Some(f), Some(b)) => PomodoroConfig::new(f, b),
                (None, Some(_), None) | (None, None, Some(_)) => {
                    return Err("pomodoro 自定义时长必须同时提供 focus_mins 与 break_mins".into());
                }
                (Some(_), _, _) => unreachable!("handled above"),
            };
            PomodoroAction::Start(config)
        }
        "pause" => PomodoroAction::Pause,
        "resume" => PomodoroAction::Resume,
        "skip" => PomodoroAction::Skip,
        "stop" => PomodoroAction::Stop,
        "status" => PomodoroAction::Status,
        other => {
            return Err(format!(
                "pomodoro 的 action 不认识：{other:?}（支持 start|pause|resume|skip|stop|status）"
            ));
        }
    };
    Ok(Control::Pomodoro(action))
}

pub(super) fn handle(app: &mut App, action: PomodoroAction) -> Value {
    let now = app.clock.mono();
    app.world.note_mono(now);
    let cmd = match action {
        PomodoroAction::Start(config) => Some(PomodoroCommand::Start(config)),
        PomodoroAction::Pause => Some(PomodoroCommand::Pause),
        PomodoroAction::Resume => Some(PomodoroCommand::Resume),
        PomodoroAction::Skip => Some(PomodoroCommand::Skip),
        PomodoroAction::Stop => Some(PomodoroCommand::Stop),
        PomodoroAction::Status => None,
    };
    if let Some(cmd) = cmd
        && let Err(e) = feed_all(app, Event::Pomodoro(cmd))
    {
        return error(&format!("番茄钟控制出错：{e}"));
    }
    json!({
        "ok": true,
        "pomodoro": status_json(app),
    })
}
