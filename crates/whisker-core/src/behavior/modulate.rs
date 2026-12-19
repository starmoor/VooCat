//! 性格（`Personality`）、动态活泼度与数值（`Needs`）对行为及微动作权重的温和调制函数。
//! 子模块导航：昼夜节律与腺苷睡眠压力调制见 `modulate/circadian.rs`。

use crate::{
    stats::{AdenosineRates, BodyState, Needs, Personality, Stats},
    time::MonoMs,
};

mod circadian;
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

impl super::BehaviorState {
    /// 更新运行时注入的本地小时（`0..=23`；越界视为清空并回退白天中性）。
    pub fn set_local_hour(&mut self, hour: u8) {
        self.runner.local_hour = (hour < 24).then_some(hour);
    }

    /// 当前已注入的本地小时（未注入时为 `None`）。
    pub fn local_hour(&self) -> Option<u8> {
        self.runner.local_hour
    }

    /// 当前生效的昼夜时段（未注入时为 `DayPhase::Neutral`）。
    pub fn day_phase(&self) -> DayPhase {
        self.runner
            .local_hour
            .map_or(DayPhase::Neutral, DayPhase::from_local_hour)
    }

    /// 当前本地小时对应的腺苷积累/清除倍率。
    pub fn adenosine_rates(&self) -> AdenosineRates {
        circadian_adenosine_rates(self.runner.local_hour)
    }

    /// 结合昼夜节律后的有效清醒预算（毫秒）；中性时段与原始 `awake_budget_ms` 完全一致。
    pub fn effective_awake_budget_ms(&self) -> u64 {
        self.awake_budget_for_fatigue(0.0)
    }

    /// 结合昼夜节律与腺苷睡眠压力后的有效清醒预算（毫秒）。
    pub(super) fn awake_budget_for_fatigue(&self, fatigue: f32) -> u64 {
        let phase = self.day_phase();
        let factor = circadian_awake_factor(phase) * (1.0 - 0.35 * sleep_pressure(fatigue, phase));
        if (factor - 1.0).abs() < f32::EPSILON {
            self.awake_budget_ms
        } else {
            ((self.awake_budget_ms as f64) * f64::from(factor))
                .round()
                .max(1.0) as u64
        }
    }

    /// 按小时分段补算离线睡眠期间的腺苷清除（终点为当前已注入本地小时；未注入时按中性倍率推进）。
    pub(crate) fn catch_up_adenosine(&self, stats: &mut Stats, slept_ms: u64) {
        const HOUR_MS: u64 = 3_600_000;
        let Some(end_hour) = self.runner.local_hour else {
            stats.advance_adenosine(BodyState::Sleeping, slept_ms, AdenosineRates::NEUTRAL);
            return;
        };
        if slept_ms == 0 {
            return;
        }
        let chunks = slept_ms.div_ceil(HOUR_MS);
        let first = slept_ms % HOUR_MS;
        let mut rem = slept_ms;
        for i in 0..chunks {
            let step = if i == 0 && first != 0 {
                first
            } else {
                HOUR_MS.min(rem)
            };
            rem -= step;
            let offset = (chunks - i) % 24;
            let hour = ((u64::from(end_hour) + 24 - offset) % 24) as u8;
            let rates = circadian_adenosine_rates(Some(hour));
            stats.advance_adenosine(BodyState::Sleeping, step, rates);
        }
    }

    #[cfg(test)]
    pub(crate) fn force_wander_due(&mut self) {
        self.wander_idle_ms = self.wander_target_ms;
    }

    #[cfg(test)]
    pub(crate) fn set_awake_ms_for_test(&mut self, ms: u64) {
        self.awake_ms = ms;
    }
}

#[cfg(test)]
mod tests {
    use super::keyboard_mash_mod;

    #[test]
    fn keyboard_mash_mod_scales_smoothly_without_step_jump() {
        let low = keyboard_mash_mod(50.0, 0.20);
        let mid = keyboard_mash_mod(50.0, 0.55);
        let below = keyboard_mash_mod(50.0, 0.74);
        let above = keyboard_mash_mod(50.0, 0.76);
        let high = keyboard_mash_mod(50.0, 1.0);
        assert!((low - 1.0).abs() < 1e-5 && (high - 2.0).abs() < 1e-5);
        assert!(low < mid && mid < below && below < above && above < high);
        assert!(above - below < 0.05, "0.75 附近应平滑过渡而非阶跃跳变");
        assert!((keyboard_mash_mod(50.0, f32::NAN) - 1.0).abs() < 1e-5);
    }

    #[test]
    fn sleep_pressure_modulates_budget_and_yawn_pct_smoothly() {
        use super::{DayPhase, roll_sleep_budget_ms, sleep_pressure, sleep_yawn_pct};
        assert_eq!(sleep_pressure(20.0, DayPhase::Neutral), 0.0);
        assert_eq!(sleep_pressure(f32::NAN, DayPhase::LateNight), 0.0);
        assert!(
            sleep_pressure(55.0, DayPhase::LateNight) > sleep_pressure(55.0, DayPhase::Morning)
        );

        let rested = roll_sleep_budget_ms(123, 20.0, DayPhase::Morning);
        let tired_late = roll_sleep_budget_ms(123, 75.0, DayPhase::LateNight);
        assert!(
            tired_late > rested,
            "tired_late={tired_late} > rested={rested}"
        );

        assert!(sleep_yawn_pct(70.0, DayPhase::Neutral) > sleep_yawn_pct(20.0, DayPhase::Neutral));
        assert!(sleep_yawn_pct(100.0, DayPhase::LateNight) <= 95);
    }
}
