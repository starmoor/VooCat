//! 性格（`Personality`）与数值（`Needs`）对行为及微动作权重的温和调制函数。

use crate::{
    stats::{Needs, Personality},
    time::MonoMs,
};

/// 重复动作降权窗口（60 秒）。
pub const VARIETY_WINDOW_MS: u64 = 60_000;
/// 60 秒内重复同一非 `Idle` 动作时的权重折扣。
pub const VARIETY_PENALTY: f32 = 0.35;

/// 将 `[25, 90]` 性格维度归一化到 `[-1, 1]`（以 50 为中性，非有限数回退 0）。
pub(super) fn norm_trait(value: f32) -> f32 {
    if value.is_finite() {
        ((value - 50.0) / 50.0).clamp(-1.0, 1.0)
    } else {
        0.0
    }
}

/// 分项钳制 `f_personality ∈ [0.5, 1.8]`、`f_needs ∈ [0.3, 2.0]`，总乘积钳制在 `[0.25, 3.0]`。
pub(super) fn clamp_mod(f_personality: f32, f_needs: f32) -> f32 {
    let fp = if f_personality.is_finite() {
        f_personality.clamp(0.5, 1.8)
    } else {
        1.0
    };
    let fn_ = if f_needs.is_finite() {
        f_needs.clamp(0.3, 2.0)
    } else {
        1.0
    };
    (fp * fn_).clamp(0.25, 3.0)
}

/// 判断某次事件 `last` 是否落在 `now` 之前 `window_ms` 毫秒以内。
pub(super) fn within_ms(last: Option<MonoMs>, now: MonoMs, window_ms: u64) -> bool {
    last.is_some_and(|at| now >= at && now.0.saturating_sub(at.0) < window_ms)
}

/// 自主散步权重调制。
pub(super) fn walk_mod(p: &Personality, n: &Needs) -> f32 {
    let fp = 1.0 + 0.45 * norm_trait(p.lively) - 0.35 * norm_trait(p.chill);
    let mut fn_ = 1.0;
    if n.fatigue > 60.0 {
        fn_ *= 0.4;
    }
    if n.weight > 70.0 {
        fn_ *= 0.7;
    }
    clamp_mod(fp, fn_)
}

/// 自主理毛权重调制。
pub(super) fn groom_mod(p: &Personality, recent_sleep_eat_drop: bool) -> f32 {
    let fp = 1.0 + 0.25 * norm_trait(p.chill);
    let fn_ = if recent_sleep_eat_drop { 1.8 } else { 1.0 };
    clamp_mod(fp, fn_)
}

/// 自主打哈欠权重调制。
pub(super) fn yawn_mod(p: &Personality, n: &Needs) -> f32 {
    let fp = 1.0 + 0.35 * norm_trait(p.chill) - 0.20 * norm_trait(p.lively);
    let fn_ = if n.fatigue >= 50.0 {
        let ratio = ((n.fatigue - 50.0) / 50.0).clamp(0.0, 1.0);
        1.0 + 0.8 * ratio
    } else {
        1.0
    };
    clamp_mod(fp, fn_)
}

/// 追逐鼠标兴趣/欲望调制。
pub(super) fn chase_mod(p: &Personality, n: &Needs) -> f32 {
    let fp = 1.0 + 0.30 * norm_trait(p.lively);
    let fn_ = if n.hunger >= 70.0 || n.thirst >= 75.0 {
        0.6
    } else {
        1.0
    };
    clamp_mod(fp, fn_)
}
