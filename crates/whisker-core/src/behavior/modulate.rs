//! 性格（`Personality`）、动态活泼度与数值（`Needs`）对行为及微动作权重的温和调制函数。
//! 子模块导航：昼夜节律与腺苷睡眠压力调制见 `modulate/circadian.rs`，状态机节律访问器与离线补算见 `modulate/state.rs`。

use crate::{
    stats::{AdenosineRates, BodyState, Needs, Personality, Stats},
    time::MonoMs,
};

mod circadian;
mod state;
pub use circadian::DayPhase;
pub(crate) use circadian::circadian_adenosine_rates;
use circadian::{circadian_awake_factor, sleep_pressure};
pub(super) use circadian::{
    circadian_sleep_fatigue_threshold, roll_sleep_budget_ms, sleep_action_factor, sleep_yawn_pct,
};

/// 重复动作降权窗口（60 秒）。
pub const VARIETY_WINDOW_MS: u64 = 60_000;
/// 60 秒内重复同一非 `Idle` 动作时的权重折扣。
pub const VARIETY_PENALTY: f32 = 0.35;

/// 将 `[0, 100]` 性格/活泼度归一化到 `[-1, 1]`（以 50 为中性，非有限数回退 0）。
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

fn lazy_from(lively: f32) -> f32 {
    if lively.is_finite() {
        (100.0 - lively.clamp(0.0, 100.0)).clamp(0.0, 100.0)
    } else {
        50.0
    }
}

/// 自主散步权重调制。
pub(super) fn walk_mod(lively: f32, n: &Needs) -> f32 {
    let fp = 1.0 + 0.45 * norm_trait(lively) - 0.35 * norm_trait(lazy_from(lively));
    let mut fn_ = 1.0;
    if n.fatigue > 60.0 {
        fn_ *= 0.4;
    }
    if n.weight > 70.0 {
        fn_ *= 0.7;
    }
    clamp_mod(fp, fn_)
}

/// 自主跳跃权重调制。
pub(super) fn jump_mod(lively: f32, n: &Needs) -> f32 {
    let fp = 1.0 + 0.50 * norm_trait(lively) - 0.35 * norm_trait(lazy_from(lively));
    let mut fn_ = 1.0;
    if n.fatigue > 55.0 {
        fn_ *= 0.5;
    }
    if n.weight > 70.0 {
        fn_ *= 0.65;
    }
    clamp_mod(fp, fn_)
}

/// 自主理毛权重调制。
pub(super) fn groom_mod(lively: f32, recent_sleep_eat_drop: bool) -> f32 {
    let fp = 1.0 + 0.25 * norm_trait(lazy_from(lively));
    let fn_ = if recent_sleep_eat_drop { 1.8 } else { 1.0 };
    clamp_mod(fp, fn_)
}

/// 自主打哈欠权重调制。
pub(super) fn yawn_mod(lively: f32, n: &Needs) -> f32 {
    let fp = 1.0 + 0.35 * norm_trait(lazy_from(lively)) - 0.20 * norm_trait(lively);
    let fn_ = if n.fatigue >= 50.0 {
        let ratio = ((n.fatigue - 50.0) / 50.0).clamp(0.0, 1.0);
        1.0 + 0.8 * ratio
    } else {
        1.0
    };
    clamp_mod(fp, fn_)
}

/// 追逐鼠标兴趣/欲望调制。
pub(super) fn chase_mod(lively: f32, n: &Needs) -> f32 {
    let fp = 1.0 + 0.30 * norm_trait(lively);
    let fn_ = if n.hunger >= 70.0 || n.thirst >= 75.0 {
        0.6
    } else {
        1.0
    };
    clamp_mod(fp, fn_)
}

/// 被拎起挣扎微动作速率调制。
pub(super) fn scruff_struggle_mod(
    p: &Personality,
    lively: f32,
    n: &Needs,
    recent_pet_60s: bool,
) -> f32 {
    let fp = 1.0 + 0.45 * norm_trait(lively)
        - 0.35 * norm_trait(p.affectionate)
        - 0.25 * norm_trait(lazy_from(lively));
    let mood = if n.happiness < 40.0 || n.fatigue > 65.0 {
        1.6
    } else {
        1.0
    };
    let pet = if recent_pet_60s { 0.3 } else { 1.0 };
    clamp_mod(fp, mood * pet)
}

/// 被拎起团起微动作速率调制。
pub(super) fn held_curl_mod(p: &Personality, lively: f32, n: &Needs) -> f32 {
    let fp = 1.0 + 0.45 * norm_trait(p.affectionate) + 0.35 * norm_trait(lazy_from(lively))
        - 0.25 * norm_trait(lively);
    let fn_ = if n.happiness >= 70.0 { 1.5 } else { 1.0 };
    clamp_mod(fp, fn_)
}

/// 回头看尾巴微动作速率调制。
pub(super) fn tail_glance_mod(p: &Personality, lively: f32, n: &Needs) -> f32 {
    let fp = 1.0 + 0.40 * norm_trait(p.curious) + 0.25 * norm_trait(lively);
    let fn_ = if n.happiness < 40.0 { 0.3 } else { 1.0 };
    clamp_mod(fp, fn_)
}

/// 走路/追逐绊一下微动作速率调制。
pub(super) fn stumble_mod(lively: f32, n: &Needs, chasing: bool) -> f32 {
    let fp = 1.0 + 0.20 * norm_trait(lively);
    let pace = if chasing { 2.0 } else { 1.0 };
    let weight = if n.weight > 70.0 { 1.3 } else { 1.0 };
    clamp_mod(fp, pace * weight)
}

/// 疯狂拍键盘微动作速率调制：按输入活跃度平滑递增（消除 0.75 处阶跃跳变）。
pub(super) fn keyboard_mash_mod(lively: f32, activity: f32) -> f32 {
    let fp = 1.0 + 0.35 * norm_trait(lively);
    let a = if activity.is_finite() {
        activity.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let t = ((a - 0.25) / 0.75).clamp(0.0, 1.0);
    let smooth = t * t * (3.0 - 2.0 * t);
    clamp_mod(fp, 1.0 + smooth)
}

/// 窗边低头观察/测距微动作速率调制：仅在距 `WindowTop` 安全边 `<= 16px` 时激活。
pub(super) fn ledge_dangle_mod(p: &Personality, lively: f32, near_window_ledge: bool) -> f32 {
    if !near_window_ledge {
        return 0.0;
    }
    let fp = 1.0 + 0.35 * norm_trait(p.curious) + 0.20 * norm_trait(lazy_from(lively));
    clamp_mod(fp, 1.5)
}

/// 三元情绪 `Affect` 对微动作触发频率的克制轻调制（平静态严格返回 `1.0`）。
pub(super) fn micro_affect_factor(affect: crate::affect::Affect, id: super::MicroId) -> f32 {
    let a = affect.sanitized();
    if a.joy == 0.0 && a.fear == 0.0 && a.anger == 0.0 {
        return 1.0;
    }
    let (j, f, g) = (a.joy, a.fear, a.anger);
    let raw = match id {
        super::MicroId::EarTwitch => 1.0 + 0.65 * f + 0.35 * g,
        super::MicroId::HeadTilt => (1.0 + 0.55 * j) * (1.0 - 0.30 * f) * (1.0 - 0.35 * g),
        super::MicroId::SlowBlink => (1.0 + 0.50 * j) * (1.0 - 0.40 * f) * (1.0 - 0.40 * g),
        super::MicroId::PawShake => (1.0 + 0.25 * j) * (1.0 - 0.35 * f) * (1.0 - 0.25 * g),
        super::MicroId::EarFlatten => (1.0 + 0.55 * f + 0.50 * g) * (1.0 - 0.30 * j),
        super::MicroId::TailWrap => (1.0 + 0.45 * j) * (1.0 - 0.40 * f) * (1.0 - 0.45 * g),
        super::MicroId::NoseLick => (1.0 + 0.35 * j) * (1.0 - 0.40 * f) * (1.0 - 0.35 * g),
        super::MicroId::BackRipple => (1.0 + 0.35 * f + 0.25 * g) * (1.0 - 0.20 * j),
        super::MicroId::LoafTuck => (1.0 + 0.45 * j) * (1.0 - 0.45 * f) * (1.0 - 0.40 * g),
        super::MicroId::WhiskerSplay => (1.0 + 0.45 * j) * (1.0 - 0.50 * f) * (1.0 - 0.35 * g),
        super::MicroId::ChirpChatter => (1.0 + 0.50 * j) * (1.0 - 0.45 * f) * (1.0 - 0.35 * g),
        super::MicroId::CheekRub => (1.0 + 0.55 * j) * (1.0 - 0.50 * f) * (1.0 - 0.45 * g),
        super::MicroId::TailTipFlick => (1.0 + 0.30 * j + 0.25 * g) * (1.0 - 0.30 * f),
        super::MicroId::EarSwivel => (1.0 + 0.35 * j + 0.45 * f) * (1.0 - 0.25 * g),
        super::MicroId::PawTuckShift => (1.0 + 0.45 * j) * (1.0 - 0.45 * f) * (1.0 - 0.40 * g),
        super::MicroId::ChinStretch => (1.0 + 0.45 * j) * (1.0 - 0.45 * f) * (1.0 - 0.40 * g),
        super::MicroId::NoseTwitch => (1.0 + 0.40 * j) * (1.0 - 0.35 * f) * (1.0 - 0.35 * g),
        super::MicroId::ShoulderRoll => (1.0 + 0.45 * j) * (1.0 - 0.45 * f) * (1.0 - 0.40 * g),
        super::MicroId::ScruffStruggle => 1.0 + 0.45 * f + 0.55 * g - 0.20 * j,
        super::MicroId::HeldCurl => (1.0 + 0.35 * j) * (1.0 - 0.45 * f) * (1.0 - 0.55 * g),
        super::MicroId::TailGlance => (1.0 + 0.30 * j) * (1.0 - 0.35 * f),
        super::MicroId::Sneeze
        | super::MicroId::Stumble
        | super::MicroId::DreamKick
        | super::MicroId::KeyboardMash
        | super::MicroId::GroomPause
        | super::MicroId::LedgeDangle => 1.0,
    };
    if raw.is_finite() {
        raw.clamp(0.35, 2.0)
    } else {
        1.0
    }
}
