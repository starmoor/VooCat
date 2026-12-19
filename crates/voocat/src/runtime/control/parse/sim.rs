//! 控制协议的模拟、同伴与开箱引导命令解析（`sim-jump`、`peer-ping`、`sim-onboard`、`sim-text`、`sim-call`、`sim-micro`）。

use serde_json::Value;
use whisker_core::geom::Point;

use super::{Control, coordinate};

pub(super) fn parse_sim_jump(value: &Value) -> Result<Control, String> {
    let target = match value.get("target") {
        None | Some(Value::Null) => None,
        Some(v) => Some(
            v.as_u64()
                .ok_or("sim-jump 的 target 必须是非负整数（0 表示地面）")?,
        ),
    };
    Ok(Control::SimJump { target })
}

pub(super) fn parse_peer_ping(cmd: &str, value: &Value) -> Result<Control, String> {
    let id = value
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| whisker_core::paths::is_safe_id(id))
        .ok_or("peer-ping 需要合法的 id")?
        .to_string();
    let pos = Point::new(coordinate(value, cmd, "x")?, coordinate(value, cmd, "y")?);
    let head = match (value.get("head_x"), value.get("head_y")) {
        (Some(_), Some(_)) => Point::new(
            coordinate(value, cmd, "head_x")?,
            coordinate(value, cmd, "head_y")?,
        ),
        _ => Point::new(pos.x.saturating_add(129), pos.y.saturating_add(165)),
    };
    let facing_left = value
        .get("facing_left")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let secs = value
        .get("secs")
        .and_then(Value::as_u64)
        .unwrap_or(5)
        .clamp(1, 60);
    Ok(Control::PeerPing {
        id,
        pos,
        head,
        facing_left,
        secs,
    })
}

pub(super) fn parse_sim_onboard(value: &Value) -> Result<Control, String> {
    let act = match value.get("act").and_then(Value::as_str) {
        None => whisker_core::onboard::OnboardAct::Package,
        Some(raw) => whisker_core::onboard::OnboardAct::parse(raw)
            .ok_or_else(|| format!("sim-onboard 的 act 不认识：{raw}"))?,
    };
    let replay = value.get("replay").and_then(Value::as_bool);
    Ok(Control::SimOnboard { act, replay })
}

pub(super) fn parse_sim_text(value: &Value) -> Result<Control, String> {
    let text = value
        .get("text")
        .and_then(Value::as_str)
        .map(str::to_string);
    let confirm = value
        .get("confirm")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let skip = value.get("skip").and_then(Value::as_bool).unwrap_or(false);
    let focus = value.get("focus").and_then(Value::as_bool).unwrap_or(false);
    if text.is_none() && !skip && !focus {
        return Err("sim-text 需要 text、focus 或 skip".into());
    }
    Ok(Control::SimText {
        text,
        confirm,
        skip,
        focus,
    })
}

pub(super) fn parse_sim_call(value: &Value) -> Control {
    let keep = value.get("keep").and_then(Value::as_bool).unwrap_or(false);
    let skip = value.get("skip").and_then(Value::as_bool).unwrap_or(false);
    let planet = value
        .get("planet")
        .and_then(Value::as_str)
        .map(str::to_string);
    let key = value
        .get("key")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let base_url = value
        .get("base_url")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let model = value
        .get("model")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    Control::SimCall {
        planet,
        key,
        base_url,
        model,
        keep,
        skip,
    }
}

pub(super) fn parse_sim_micro(value: &Value) -> Result<Control, String> {
    let raw = value
        .get("id")
        .and_then(Value::as_str)
        .ok_or("sim-micro 需要 id")?;
    let id = whisker_core::behavior::MicroId::parse(raw)
        .ok_or_else(|| format!("sim-micro 的 id 不认识：{raw:?}"))?;
    let variant = match value.get("variant") {
        None | Some(Value::Null) => None,
        Some(v) => Some(
            v.as_u64()
                .and_then(|n| u8::try_from(n).ok())
                .ok_or("sim-micro 的 variant 必须是 0..=255 整数")?,
        ),
    };
    Ok(Control::SimMicro { id, variant })
}
