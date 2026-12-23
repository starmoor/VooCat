//! Phase 2 T6 生理调试控制协议解析与执行：支持四分区快照查询、状态写入、仅内存 `BioTuning` 覆盖/重置与时间快进。

use serde_json::{Value, json};
use whisker_platform::bio_debug::{
    BioDebugAction, BioStateWrite, BioTimeStep, BioTuning, GrowthPacePreset,
};

use super::{App, Control, error};
use crate::runtime::driver::BioDebugPanelView;

/// `bio-debug` 控制命令载荷。
#[derive(Debug, Clone, PartialEq)]
pub(in crate::runtime) enum BioDebugControl {
    /// 只读查询 4 分区快照、Win7 兼容纯文本面板与审计流。
    Snapshot,
    /// 执行状态直写、内存 `BioTuning` 覆盖/重置或时间快进。
    Action(BioDebugAction),
}

pub(super) fn parse(value: &Value) -> Result<Control, String> {
    let op = value
        .get("op")
        .and_then(Value::as_str)
        .unwrap_or("snapshot");
    let cmd = match op {
        "snapshot" => BioDebugControl::Snapshot,
        "write-state" => BioDebugControl::Action(BioDebugAction::ApplyState(parse_state(value)?)),
        "set-pace" => {
            let raw = value
                .get("preset")
                .and_then(Value::as_str)
                .ok_or("bio-debug set-pace 需要 preset")?;
            let preset = parse_pace_preset(raw)?;
            BioDebugControl::Action(BioDebugAction::SetGrowthPacePreset(preset))
        }
        "set-tuning" => BioDebugControl::Action(BioDebugAction::ApplyTuning(parse_tuning(value)?)),
        "reset-tuning" => BioDebugControl::Action(BioDebugAction::ResetTuning),
        "fast-forward" => {
            let raw = value
                .get("step")
                .and_then(Value::as_str)
                .ok_or("bio-debug fast-forward 需要 step")?;
            let step = parse_time_step(raw)?;
            BioDebugControl::Action(BioDebugAction::FastForward(step))
        }
        other => return Err(format!("bio-debug 的 op 不认识：{other:?}")),
    };
    Ok(Control::BioDebug(cmd))
}

pub(super) fn handle(app: &mut App, cmd: BioDebugControl) -> Value {
    let feedback = match cmd {
        BioDebugControl::Snapshot => None,
        BioDebugControl::Action(action) => {
            let now = app.clock.mono();
            match app.handle_bio_debug_action(action, now) {
                Ok(msg) => Some(msg),
                Err(e) => return error(&format!("bio-debug 执行失败：{e}")),
            }
        }
    };
    let snap = app.build_bio_debug_snapshot();
    let panel = BioDebugPanelView::from_snapshot(&snap);
    let tuning = app.bio_debug.tuning();
    let recent_logs = app.bio_debug.audit_ring().formatted_lines();
    json!({
        "ok": true,
        "feedback": feedback,
        "overridden": tuning.is_overridden(),
        "override_banner": panel.override_banner,
        "panel": panel.to_json(),
        "panel_text": panel.render_plain_text(),
        "recent_bio_logs": recent_logs,
        "persisted": false,
    })
}

fn opt_f32(value: &Value, key: &str, default: f32) -> Result<f32, String> {
    match value.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(v) => v
            .as_f64()
            .map(|n| n as f32)
            .ok_or_else(|| format!("bio-debug 的 {key} 必须是数字")),
    }
}

fn parse_state(value: &Value) -> Result<BioStateWrite, String> {
    let base = BioStateWrite::default();
    let affect = match value.get("affect") {
        None | Some(Value::Null) => base.affect,
        Some(v) => {
            let arr = v
                .as_array()
                .filter(|a| a.len() == 3)
                .ok_or("bio-debug 的 affect 必须是长度为 3 的数字数组")?;
            let a0 = arr[0].as_f64().ok_or("bio-debug 的 affect[0] 必须是数字")? as f32;
            let a1 = arr[1].as_f64().ok_or("bio-debug 的 affect[1] 必须是数字")? as f32;
            let a2 = arr[2].as_f64().ok_or("bio-debug 的 affect[2] 必须是数字")? as f32;
            [a0, a1, a2]
        }
    };
    Ok(BioStateWrite {
        body_fat: opt_f32(value, "body_fat", base.body_fat)?,
        muscle: opt_f32(value, "muscle", base.muscle)?,
        stomach_fullness: opt_f32(value, "stomach_fullness", base.stomach_fullness)?,
        treat_satiation: opt_f32(value, "treat_satiation", base.treat_satiation)?,
        energy_balance: opt_f32(value, "energy_balance", base.energy_balance)?,
        social_battery: opt_f32(value, "social_battery", base.social_battery)?,
        trust: opt_f32(value, "trust", base.trust)?,
        affect,
    })
}

fn parse_tuning(value: &Value) -> Result<BioTuning, String> {
    let base = BioTuning::default();
    let trust_daily_cap_override = match value.get("trust_daily_cap_override") {
        None | Some(Value::Null) => None,
        Some(v) => Some(
            v.as_f64()
                .map(|n| n as f32)
                .ok_or("bio-debug 的 trust_daily_cap_override 必须是数字")?,
        ),
    };
    Ok(BioTuning {
        growth_pace: opt_f32(value, "growth_pace", base.growth_pace)?,
        fat_gain_kcal_base: opt_f32(value, "fat_gain_kcal_base", base.fat_gain_kcal_base)?,
        fat_burn_kcal_base: opt_f32(value, "fat_burn_kcal_base", base.fat_burn_kcal_base)?,
        energy_deadzone_kcal: opt_f32(value, "energy_deadzone_kcal", base.energy_deadzone_kcal)?,
        meal_refuse_fullness: opt_f32(value, "meal_refuse_fullness", base.meal_refuse_fullness)?,
        treat_refuse_satiation: opt_f32(
            value,
            "treat_refuse_satiation",
            base.treat_refuse_satiation,
        )?,
        social_battery_drain_per_sec: opt_f32(
            value,
            "social_battery_drain_per_sec",
            base.social_battery_drain_per_sec,
        )?,
        trust_daily_cap_override,
    })
}

fn parse_pace_preset(raw: &str) -> Result<GrowthPacePreset, String> {
    match raw {
        "1x" | "1.0x" | "realistic" | "realistic_1x" => Ok(GrowthPacePreset::Realistic),
        "2.5x" | "gentle" | "gentle_2_5x" => Ok(GrowthPacePreset::Gentle),
        "5x" | "5.0x" | "standard" | "standard_5x" => Ok(GrowthPacePreset::Standard),
        "20x" | "20.0x" | "turbo" | "turbo_20x" => Ok(GrowthPacePreset::Turbo),
        other => Err(format!("bio-debug 的 preset 不认识：{other:?}")),
    }
}

fn parse_time_step(raw: &str) -> Result<BioTimeStep, String> {
    match raw {
        "1h" | "+1h" | "plus_1h" => Ok(BioTimeStep::Plus1Hour),
        "8h" | "+8h" | "overnight_8h" => Ok(BioTimeStep::Overnight8Hours),
        "24h" | "+24h" | "plus_24h" => Ok(BioTimeStep::Plus24Hours),
        "3d" | "+3d" | "offline_3d" => Ok(BioTimeStep::Offline3Days),
        other => Err(format!("bio-debug 的 step 不认识：{other:?}")),
    }
}
