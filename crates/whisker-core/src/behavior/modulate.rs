//! 性格（`Personality`）、动态活泼度与数值（`Needs`）对行为及微动作权重的温和调制函数。

use crate::{
    stats::{Needs, Personality},
    time::MonoMs,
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

/// 本地昼夜时段（由运行时按本地小时注入；未注入时默认 `Neutral` 保持旧单测完全兼容）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DayPhase {
    /// 未注入时段或白天中性（11:00–19:00）：全部调制因子为 1.0。
    #[default]
    Neutral,
    /// 破晓（05:00–07:00）：刚醒微慵懒。
    Dawn,
    /// 清晨/上午（07:00–11:00）：略更活泼，清醒预算更宽裕。
    Morning,
    /// 傍晚/晚间（19:00–23:00）：渐入放松，微增打哈欠与小憩倾向。
    Evening,
    /// 深夜（23:00–05:00）：更易犯困打哈欠，清醒预算收紧，漫步/跳跃略收敛。
    LateNight,
}

impl DayPhase {
    /// 将本地小时（`0..=23`）映射为昼夜时段；越界值安全回退为 `Neutral`。
    pub const fn from_local_hour(hour: u8) -> Self {
        match hour {
            23 | 0..=4 => Self::LateNight,
            5..=6 => Self::Dawn,
            7..=10 => Self::Morning,
            11..=18 => Self::Neutral,
            19..=22 => Self::Evening,
            _ => Self::Neutral,
        }
    }

    /// 供 mod 状态快照与日志使用的稳定键名。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Neutral => "neutral",
            Self::Dawn => "dawn",
            Self::Morning => "morning",
            Self::Evening => "evening",
            Self::LateNight => "late_night",
        }
    }
}

/// 昼夜节律对清醒预算（`awake_budget_ms`）的轻度倍率。
pub(super) const fn circadian_awake_factor(phase: DayPhase) -> f32 {
    match phase {
        DayPhase::LateNight => 0.68,
        DayPhase::Evening => 0.88,
        DayPhase::Dawn => 0.92,
        DayPhase::Neutral => 1.0,
        DayPhase::Morning => 1.20,
    }
}

/// 昼夜节律对触发回窝睡眠的疲劳阈值微调（中性保持 70.0）。
pub(super) const fn circadian_sleep_fatigue_threshold(phase: DayPhase) -> f32 {
    match phase {
        DayPhase::LateNight => 62.0,
        DayPhase::Evening => 67.0,
        DayPhase::Dawn => 68.0,
        DayPhase::Neutral => 70.0,
        DayPhase::Morning => 74.0,
    }
}

/// 昼夜节律对睡前插播打哈欠的概率百分比微调（中性保持 35%）。
pub(super) const fn circadian_sleep_yawn_pct(phase: DayPhase) -> u64 {
    match phase {
        DayPhase::LateNight => 65,
        DayPhase::Evening | DayPhase::Dawn => 45,
        DayPhase::Neutral => 35,
        DayPhase::Morning => 20,
    }
}

/// 昼夜节律对 5 个自主日常动作权重的克制倍率（中性全为 1.0，固定/动态权重模式均生效）。
pub(super) const fn circadian_action_factor(action: super::AmbientAction, phase: DayPhase) -> f32 {
    use super::AmbientAction as A;
    match (phase, action) {
        (DayPhase::Neutral, _) => 1.0,
        (DayPhase::LateNight, A::Yawn) => 1.75,
        (DayPhase::LateNight, A::Walk) => 0.78,
        (DayPhase::LateNight, A::Jump) => 0.72,
        (DayPhase::LateNight, A::Idle) => 1.15,
        (DayPhase::LateNight, A::Groom) => 1.0,
        (DayPhase::Evening, A::Yawn) => 1.25,
        (DayPhase::Evening, A::Walk) => 0.92,
        (DayPhase::Evening, A::Jump) => 0.90,
        (DayPhase::Evening, A::Idle) => 1.05,
        (DayPhase::Evening, A::Groom) => 1.0,
        (DayPhase::Dawn, A::Yawn) => 1.20,
        (DayPhase::Dawn, A::Walk) => 0.92,
        (DayPhase::Dawn, A::Jump) => 0.90,
        (DayPhase::Dawn, A::Idle) => 1.05,
        (DayPhase::Dawn, A::Groom) => 1.0,
        (DayPhase::Morning, A::Yawn) => 0.72,
        (DayPhase::Morning, A::Walk) => 1.18,
        (DayPhase::Morning, A::Jump) => 1.15,
        (DayPhase::Morning, A::Idle) => 0.92,
        (DayPhase::Morning, A::Groom) => 1.0,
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

    /// 结合昼夜节律后的有效清醒预算（毫秒）；中性时段与原始 `awake_budget_ms` 完全一致。
    pub fn effective_awake_budget_ms(&self) -> u64 {
        let factor = circadian_awake_factor(self.day_phase());
        if (factor - 1.0).abs() < f32::EPSILON {
            self.awake_budget_ms
        } else {
            ((self.awake_budget_ms as f64) * f64::from(factor))
                .round()
                .max(1.0) as u64
        }
    }

    #[cfg(test)]
    pub(crate) fn force_wander_due(&mut self) {
        self.wander_idle_ms = self.wander_target_ms;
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
}
