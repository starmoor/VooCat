//! 双层心情（长期心境 `MoodTone` + 三元瞬时情绪 `Affect`）对行为权重的独立乘子调制（`ID-31`）。
//! 平静态 `Affect::default()`（`0, 0, 0`）与默认心境 `MoodTone::Content` 严格返回 `1.0`，保证开发期基准分布零漂移。

use crate::affect::Affect;
use crate::stats::CapabilityView;
#[cfg(test)]
use crate::stats::MoodTone;

use super::{ActionWeights, Behavior};

/// 行为权重乘子下限（防止零死锁或负权重）。
pub const AFFECT_MULT_MIN: f32 = 0.25;
/// 行为权重乘子上限。
pub const AFFECT_MULT_MAX: f32 = 2.0;

/// 按三元情绪 `Affect` 计算对指定行为的独立权重乘子，结果严格有限且位于 `[0.25, 2.0]`。
///
/// - 平静态 `(0, 0, 0)` 严格返回 `1.0`。
/// - `joy` 偏高：温和提升 `Knead`、`Nuzzle`、`Pounce`、`Stretch`（纯开心上限 `<= 1.85`）。
/// - `fear` 偏高：抑制 `Walk`、`Pounce`、`ChaseCursor`（纯惊恐下限 `>= 0.30`），提升 `Peek` 与 `Groom`。
/// - `anger` 偏高：抑制 `Nuzzle`、`Knead`（纯愤怒下限 `>= 0.25`），适度提升 `Walk`、`Stretch`、`Idle`。
pub fn affect_weight_multiplier(affect: Affect, behavior: Behavior) -> f32 {
    let a = affect.sanitized();
    if a.joy == 0.0 && a.fear == 0.0 && a.anger == 0.0 {
        return 1.0;
    }
    let (j, f, g) = (a.joy, a.fear, a.anger);
    let raw = match behavior {
        Behavior::Knead => (1.0 + 0.65 * j) * (1.0 - 0.55 * f) * (1.0 - 0.70 * g),
        Behavior::Nuzzle => (1.0 + 0.65 * j) * (1.0 - 0.50 * f) * (1.0 - 0.72 * g),
        Behavior::Pounce => (1.0 + 0.55 * j) * (1.0 - 0.65 * f) * (1.0 + 0.15 * g),
        Behavior::Stretch => (1.0 + 0.45 * j) * (1.0 - 0.25 * f) * (1.0 + 0.30 * g),
        Behavior::Walk => (1.0 + 0.15 * j) * (1.0 - 0.65 * f) * (1.0 + 0.35 * g),
        Behavior::Jump => (1.0 + 0.20 * j) * (1.0 - 0.45 * f) * (1.0 + 0.15 * g),
        Behavior::ChaseCursor => (1.0 + 0.30 * j) * (1.0 - 0.68 * f) * (1.0 + 0.10 * g),
        Behavior::Peek => (1.0 - 0.15 * j) * (1.0 + 0.75 * f) * (1.0 - 0.15 * g),
        Behavior::Groom => (1.0 + 0.10 * j) * (1.0 + 0.55 * f) * (1.0 - 0.10 * g),
        Behavior::Idle => (1.0 - 0.10 * j) * (1.0 + 0.20 * f) * (1.0 + 0.25 * g),
        Behavior::Watch => (1.0 + 0.10 * j) * (1.0 + 0.25 * f) * (1.0 + 0.20 * g),
        Behavior::Yawn => (1.0 + 0.15 * j) * (1.0 - 0.35 * f) * (1.0 - 0.20 * g),
        Behavior::Greet => (1.0 + 0.35 * j) * (1.0 - 0.45 * f) * (1.0 - 0.45 * g),
        Behavior::ChasePeer => (1.0 + 0.35 * j) * (1.0 - 0.50 * f) * (1.0 - 0.30 * g),
        Behavior::Sleep | Behavior::Type | Behavior::Held | Behavior::Drop => 1.0,
    };
    if raw.is_finite() {
        raw.clamp(AFFECT_MULT_MIN, AFFECT_MULT_MAX)
    } else {
        1.0
    }
}

/// 按 L4 只读 `CapabilityView`（体能、活泼度、社交电量过载与微天气联动）连续调制行为权重乘子，
/// 结果严格有限且位于 `[AFFECT_MULT_MIN, AFFECT_MULT_MAX]`。
pub fn capability_weight_multiplier(cap: &CapabilityView, behavior: Behavior) -> f32 {
    let stamina = if cap.physical_stamina.is_finite() {
        cap.physical_stamina.clamp(0.05, 1.0)
    } else {
        0.5
    };
    let lively_norm = if cap.effective_lively.is_finite() {
        (cap.effective_lively / 100.0).clamp(0.03, 1.0)
    } else {
        0.5
    };
    let sleep_p = if cap.sleep_pressure.is_finite() {
        cap.sleep_pressure.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let weather_mob = if cap.weather_mod.mobility_weight_mult.is_finite() {
        cap.weather_mod.mobility_weight_mult.clamp(0.5, 1.5)
    } else {
        1.0
    };
    let jump_scale = if cap.jump_height_scale.is_finite() {
        cap.jump_height_scale.clamp(0.45, 1.25)
    } else {
        1.0
    };
    let over = cap.overstimulated;

    let raw = match behavior {
        Behavior::Walk => {
            let energy = 0.65 + 0.50 * stamina;
            let social = if over { 0.85 } else { 1.0 };
            energy * weather_mob * social
        }
        Behavior::Jump => {
            let energy = (0.50 + 0.65 * stamina) * (0.60 + 0.40 * jump_scale);
            let social = if over { 0.70 } else { 1.0 };
            energy * weather_mob * social
        }
        Behavior::Groom => {
            if over {
                1.45
            } else {
                1.0 + 0.15 * (1.0 - lively_norm)
            }
        }
        Behavior::Yawn | Behavior::Sleep => {
            let excess = (sleep_p - 0.35).max(0.0) / 0.65;
            1.0 + 0.45 * excess + cap.weather_mod.sleep_pressure_offset.max(0.0) * 1.5
        }
        Behavior::Idle => {
            let rest = 0.85 + 0.35 * (1.0 - lively_norm) + 0.20 * sleep_p;
            if over { rest * 1.15 } else { rest }
        }
        Behavior::Pounce | Behavior::ChaseCursor | Behavior::ChasePeer => {
            let energy = 0.55 + 0.60 * stamina;
            if over { energy * 0.50 } else { energy }
        }
        Behavior::Nuzzle | Behavior::Knead | Behavior::Greet => {
            if over {
                0.45
            } else {
                0.85 + 0.30 * (cap.effective_dependency.clamp(0.0, 100.0) / 100.0)
            }
        }
        Behavior::Stretch | Behavior::Peek | Behavior::Watch => 0.85 + 0.30 * lively_norm,
        Behavior::Type | Behavior::Held | Behavior::Drop => 1.0,
    };
    if raw.is_finite() {
        raw.clamp(AFFECT_MULT_MIN, AFFECT_MULT_MAX)
    } else {
        1.0
    }
}

/// 将 L4 `CapabilityView` 的连续权重乘子应用到自主日常 5 槽动作权重上，保持各槽有限非负。
pub fn apply_capability_to_action_weights(
    weights: ActionWeights,
    cap: &CapabilityView,
) -> ActionWeights {
    let scale = |w: f32, b: Behavior| {
        let out = w * capability_weight_multiplier(cap, b);
        if out.is_finite() { out.max(0.0) } else { 0.0 }
    };
    ActionWeights {
        walk: scale(weights.walk, Behavior::Walk),
        jump: scale(weights.jump, Behavior::Jump),
        groom: scale(weights.groom, Behavior::Groom),
        yawn: scale(weights.yawn, Behavior::Yawn),
        idle: scale(weights.idle, Behavior::Idle),
    }
}

/// 按长期心境 `MoodTone` 计算对指定行为的独立权重乘子，结果严格有限且位于 `[0.25, 2.0]`。
///
/// - `MoodTone::Content`（默认平静心境）对全部动作严格返回 `1.0`。
/// - `MoodTone::Delighted`（愉悦）适度提高活跃、撒娇、玩耍类动作权重。
/// - `MoodTone::Weary`（倦怠）与 `MoodTone::Low`（低落）适度提高休息/发呆类动作权重并压低剧烈跳跃/奔跑类动作权重。
#[cfg(test)]
pub fn mood_tone_weight_multiplier(tone: MoodTone, behavior: Behavior) -> f32 {
    match tone {
        MoodTone::Content => 1.0,
        MoodTone::Delighted => match behavior {
            Behavior::Knead | Behavior::Nuzzle | Behavior::Pounce => 1.28,
            Behavior::Stretch | Behavior::Greet | Behavior::ChaseCursor | Behavior::ChasePeer => {
                1.20
            }
            Behavior::Jump | Behavior::Walk => 1.15,
            Behavior::Peek | Behavior::Watch | Behavior::Groom => 1.05,
            Behavior::Idle | Behavior::Yawn => 0.90,
            Behavior::Sleep | Behavior::Type | Behavior::Held | Behavior::Drop => 1.0,
        },
        MoodTone::Weary => match behavior {
            Behavior::Sleep | Behavior::Yawn => 1.35,
            Behavior::Idle => 1.25,
            Behavior::Groom => 1.05,
            Behavior::Jump | Behavior::Pounce | Behavior::ChaseCursor | Behavior::ChasePeer => 0.55,
            Behavior::Walk => 0.72,
            Behavior::Knead | Behavior::Nuzzle | Behavior::Stretch | Behavior::Greet => 0.82,
            Behavior::Peek | Behavior::Watch => 0.85,
            Behavior::Type | Behavior::Held | Behavior::Drop => 1.0,
        },
        MoodTone::Low => match behavior {
            Behavior::Sleep | Behavior::Idle => 1.40,
            Behavior::Yawn => 1.30,
            Behavior::Groom => 0.95,
            Behavior::Jump | Behavior::Pounce | Behavior::ChaseCursor | Behavior::ChasePeer => 0.45,
            Behavior::Walk => 0.62,
            Behavior::Knead | Behavior::Nuzzle | Behavior::Greet => 0.68,
            Behavior::Stretch | Behavior::Peek | Behavior::Watch => 0.78,
            Behavior::Type | Behavior::Held | Behavior::Drop => 1.0,
        },
    }
}

/// 综合长期心境 `MoodTone` 与瞬时情绪 `Affect` 的双层动作权重乘子，安全钳位至 `[AFFECT_MULT_MIN, AFFECT_MULT_MAX]`。
#[cfg(test)]
pub fn combined_mood_affect_multiplier(tone: MoodTone, affect: Affect, behavior: Behavior) -> f32 {
    let raw =
        mood_tone_weight_multiplier(tone, behavior) * affect_weight_multiplier(affect, behavior);
    if raw.is_finite() {
        raw.clamp(AFFECT_MULT_MIN, AFFECT_MULT_MAX)
    } else {
        1.0
    }
}
