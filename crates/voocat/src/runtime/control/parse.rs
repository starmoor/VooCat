//! 控制协议 JSON 行命令解析器，将请求文本反序列化为 `Control` 枚举。
//! 子模块导航：模拟窗口解析 `windows`，模拟与引导命令解析 `sim`。

use std::path::PathBuf;

use serde_json::Value;
use whisker_core::{geom::Point, perceive::Lifecycle, stats::Action};

use super::{Control, MAX_CHAT_CHARS};

mod sim;
mod windows;
use windows::parse_sim_windows;

/// 取一个 32 位整数分量。缺了或超出范围的值都报错，不悄悄截断成别的坐标。
pub(super) fn coordinate(value: &Value, cmd: &str, field: &str) -> Result<i32, String> {
    let raw = value
        .get(field)
        .and_then(Value::as_i64)
        .ok_or_else(|| format!("{cmd} 需要 {field}"))?;
    i32::try_from(raw).map_err(|_| format!("{cmd} 的 {field} 超出范围：{raw}"))
}

pub(in crate::runtime) fn parse(line: &str) -> Result<Control, String> {
    let value: Value = serde_json::from_str(line).map_err(|e| format!("请求不是 JSON：{e}"))?;
    let cmd = value
        .get("cmd")
        .and_then(Value::as_str)
        .ok_or("请求里没有 cmd")?;
    match cmd {
        "status" => Ok(Control::Status),
        "stop" => Ok(Control::Stop {
            reason: value
                .get("reason")
                .and_then(Value::as_str)
                .unwrap_or("stop 命令")
                .to_string(),
        }),
        "frame" => Ok(Control::Frame {
            path: value.get("path").and_then(Value::as_str).map(PathBuf::from),
        }),
        "dump-terrain" => Ok(Control::DumpTerrain),
        "shot" => Ok(Control::Shot {
            path: value.get("path").and_then(Value::as_str).map(PathBuf::from),
            padding: value
                .get("padding")
                .and_then(Value::as_i64)
                .unwrap_or(120)
                .clamp(0, 2000) as i32,
        }),
        "sim-cursor" => Ok(Control::SimCursor {
            pos: Point::new(coordinate(&value, cmd, "x")?, coordinate(&value, cmd, "y")?),
            secs: value
                .get("secs")
                .and_then(Value::as_u64)
                .unwrap_or(5)
                .min(600),
        }),
        "sim-drag" => {
            // 不给就当 0。
            let step = |field: &str| match value.get(field).and_then(Value::as_i64) {
                None => Ok(0),
                Some(raw) => {
                    i32::try_from(raw).map_err(|_| format!("sim-drag 的 {field} 超出范围：{raw}"))
                }
            };
            let hold_ms = match value.get("hold_ms") {
                None | Some(Value::Null) => 0,
                Some(v) => v
                    .as_u64()
                    .ok_or("sim-drag 的 hold_ms 必须是非负整数")?
                    .min(30_000),
            };
            Ok(Control::SimDrag {
                dx: step("dx")?,
                dy: step("dy")?,
                hold_ms,
            })
        }
        "sim-release" => Ok(Control::SimRelease),
        "reload-reminders" => Ok(Control::ReloadReminders),
        "snooze-reminder" => Ok(Control::SnoozeReminder {
            minutes: value
                .get("minutes")
                .and_then(Value::as_u64)
                .unwrap_or(10)
                .clamp(1, 24 * 60),
        }),
        "reload-settings" => Ok(Control::ReloadSettings),
        "chat" => {
            let text = value
                .get("text")
                .and_then(Value::as_str)
                .ok_or("chat 需要 text")?
                .trim()
                .to_string();
            // 这段话会整句进提示词与聊天历史。不设上限，一条超长输入能把后面每一轮都撑大。
            if text.chars().count() > MAX_CHAT_CHARS {
                return Err(format!("话太长了，最多 {MAX_CHAT_CHARS} 个字"));
            }
            Ok(Control::Chat { text })
        }
        "sim-say" => {
            let text = value
                .get("text")
                .and_then(Value::as_str)
                .ok_or("sim-say 需要 text")?;
            let kind = match value.get("kind") {
                None | Some(Value::Null) => whisker_core::behavior::SpeechKind::Passive,
                Some(v) => {
                    let raw = v.as_str().ok_or("sim-say 的 kind 必须是字符串")?;
                    whisker_core::behavior::SpeechKind::parse(raw)
                        .ok_or_else(|| format!("sim-say 的 kind 不认识：{raw:?}"))?
                }
            };
            Ok(Control::SimSay {
                text: text.to_string(),
                ms: value
                    .get("ms")
                    .and_then(Value::as_u64)
                    .unwrap_or(4000)
                    .min(600_000),
                kind,
            })
        }
        "sim-action" => {
            let action = match value.get("what").and_then(Value::as_str) {
                Some("eat") => Action::Eat,
                Some("drink") => Action::Drink,
                Some("play") => Action::Play,
                Some("snack") => Action::Snack,
                Some("pet") => Action::Pet,
                other => return Err(format!("sim-action 的 what 不认识：{other:?}")),
            };
            Ok(Control::SimAction { action })
        }
        "sim-focus" => {
            let exe = value
                .get("exe")
                .and_then(Value::as_str)
                .ok_or("sim-focus 需要 exe")?;
            Ok(Control::SimFocus {
                exe: exe.to_string(),
                title: value
                    .get("title")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                secs: value
                    .get("secs")
                    .and_then(Value::as_u64)
                    .unwrap_or(600)
                    .min(3600),
            })
        }
        "sim-idle" => Ok(Control::SimIdle {
            ms: value
                .get("ms")
                .and_then(Value::as_u64)
                .ok_or("sim-idle 需要 ms")?,
            secs: value
                .get("secs")
                .and_then(Value::as_u64)
                .unwrap_or(30)
                .min(3600),
        }),
        "sim-clock" => Ok(Control::SimClock {
            offset_secs: coordinate(&value, cmd, "offset_secs")?,
            secs: value
                .get("secs")
                .and_then(Value::as_u64)
                .unwrap_or(600)
                .min(3600),
        }),
        "sim-session" => {
            let what = match value.get("what").and_then(Value::as_str) {
                Some("lock") => Lifecycle::Lock,
                Some("unlock") => Lifecycle::Unlock,
                Some("connect") => Lifecycle::RemoteConnect,
                Some("disconnect") => Lifecycle::RemoteDisconnect,
                Some("suspend") => Lifecycle::Suspend,
                Some("resume") => Lifecycle::Resume,
                Some("boot") => Lifecycle::Boot,
                other => return Err(format!("sim-session 的 what 不认识：{other:?}")),
            };
            Ok(Control::SimSession {
                what,
                ago_ms: value
                    .get("ago_ms")
                    .and_then(Value::as_u64)
                    .unwrap_or(0)
                    .min(7 * 86_400_000),
            })
        }
        "mod-list" => Ok(Control::ModList),
        "mod-reload" => Ok(Control::ModReload),
        "sim-tool" => {
            let name = value
                .get("name")
                .and_then(Value::as_str)
                .filter(|name| !name.trim().is_empty())
                .ok_or("sim-tool 需要 name")?
                .to_string();
            // 不给参数当空表。给了就得是对象：工具的参数都是具名字段。
            let args = value.get("args").cloned().unwrap_or(Value::Null);
            if !args.is_null() && !args.is_object() {
                return Err("sim-tool 的 args 要是一个 JSON 对象".into());
            }
            Ok(Control::SimTool { name, args })
        }
        "sim-password" => {
            let on = value
                .get("on")
                .and_then(Value::as_bool)
                .ok_or("sim-password 需要布尔值 on")?;
            Ok(Control::SimPassword { on })
        }
        "sim-windows" => parse_sim_windows(&value),
        "sim-jump" => sim::parse_sim_jump(&value),
        "peer-ping" => sim::parse_peer_ping(cmd, &value),
        "sim-onboard" => sim::parse_sim_onboard(&value),
        "sim-text" => sim::parse_sim_text(&value),
        "sim-call" => Ok(sim::parse_sim_call(&value)),
        "sim-micro" => sim::parse_sim_micro(&value),
        "pomodoro" => super::pomodoro::parse(&value),
        "sim-laser" => super::laser::parse(&value),
        "sim-peek-box" => super::peek_box::parse(&value),
        "sim-treat" => super::treat::parse(&value),
        "sim-yarn" => super::yarn::parse(&value),
        "sim-weather" => super::weather::parse(&value),
        "sim-env" => super::env_act::parse(&value),
        "sim-nest" => super::nest_pawprints::parse_nest(&value),
        "sim-pawprints" => Ok(Control::SimPawprints),
        "sim-skit" => super::peer_skit::parse(&value),
        "sim-timer" => super::timer_pedometer::parse_timer(&value),
        "sim-pedometer" => Ok(Control::SimPedometer),
        "sim-drink" => Ok(Control::SimDrink),
        "sim-todo-clear" => Ok(Control::SimTodoClear),
        "sim-reset-props" => Ok(Control::SimResetProps),
        "sim-breathe" => {
            let enable = match value.get("enable") {
                None | Some(Value::Null) => None,
                Some(v) => Some(v.as_bool().ok_or("sim-breathe 的 enable 需要布尔值")?),
            };
            Ok(Control::SimBreathe { enable })
        }
        "sim-plant" => {
            let action = match value.get("action") {
                None | Some(Value::Null) => super::water_bowl_todo::PlantAction::Toggle,
                Some(v) => match v.as_str() {
                    Some("toggle") => super::water_bowl_todo::PlantAction::Toggle,
                    Some("on") => super::water_bowl_todo::PlantAction::On,
                    Some("off") => super::water_bowl_todo::PlantAction::Off,
                    Some("water") => super::water_bowl_todo::PlantAction::Water,
                    other => return Err(format!("sim-plant 的 action 不认识：{other:?}")),
                },
            };
            Ok(Control::SimPlant(action))
        }
        "sim-milestone" => {
            let tier = match value.get("tier") {
                None | Some(Value::Null) => None,
                Some(v) => {
                    let raw = v.as_str().ok_or("sim-milestone 的 tier 必须是字符串")?;
                    Some(
                        whisker_core::world::MilestoneEggTier::parse(raw)
                            .ok_or_else(|| format!("sim-milestone 的 tier 不认识：{raw:?}"))?,
                    )
                }
            };
            Ok(Control::SimMilestone { tier })
        }
        "sim-engagement" => Ok(Control::SimEngagement),
        "bio-debug" => super::bio_debug::parse(&value),
        other => Err(format!("未知命令 {other:?}")),
    }
}
