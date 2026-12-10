//! 昼夜节律时段与腺苷睡眠压力曲线调制函数。

use crate::stats::AdenosineRates;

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
pub(in crate::behavior) const fn circadian_sleep_fatigue_threshold(phase: DayPhase) -> f32 {
    match phase {
        DayPhase::LateNight => 62.0,
        DayPhase::Evening => 67.0,
        DayPhase::Dawn => 68.0,
        DayPhase::Neutral => 70.0,
        DayPhase::Morning => 74.0,
    }
}

/// 昼夜节律对睡前插播打哈欠的概率百分比微调（中性保持 35%）。
const fn circadian_sleep_yawn_pct(phase: DayPhase) -> u64 {
    match phase {
        DayPhase::LateNight => 65,
        DayPhase::Evening | DayPhase::Dawn => 45,
        DayPhase::Neutral => 35,
        DayPhase::Morning => 20,
    }
}

/// 昼夜节律对 5 个自主日常动作权重的克制倍率（中性全为 1.0，固定/动态权重模式均生效）。
const fn circadian_action_factor(action: crate::behavior::AmbientAction, phase: DayPhase) -> f32 {
    use crate::behavior::AmbientAction as A;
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

/// 腺苷睡眠压力开始驱动困意与动作倾向的起始疲劳值（默认初值 20.0 位于其下，保持既有行为兼容）。
const ADENOSINE_PRESSURE_ONSET: f32 = 35.0;

/// 将可选本地小时映射为腺苷积累/清除倍率（深夜积累最快且清除略深，区分上午清醒与午后低谷）。
pub(crate) const fn circadian_adenosine_rates(local_hour: Option<u8>) -> AdenosineRates {
    match local_hour {
        Some(23 | 0..=4) => AdenosineRates {
            awake_mult: 1.55,
            sleep_mult: 1.25,
        },
        Some(5..=6) => AdenosineRates {
            awake_mult: 0.90,
            sleep_mult: 1.05,
        },
        Some(7..=10) => AdenosineRates {
            awake_mult: 0.78,
            sleep_mult: 0.85,
        },
        Some(11..=12 | 17..=18) => AdenosineRates::NEUTRAL,
        Some(13..=16) => AdenosineRates {
            awake_mult: 1.15,
            sleep_mult: 0.95,
        },
        Some(19..=22) => AdenosineRates {
            awake_mult: 1.25,
            sleep_mult: 1.15,
        },
        None | Some(_) => AdenosineRates::NEUTRAL,
    }
}

/// 结合疲劳度与昼夜入睡阈值平滑归一化的睡眠压力（`[0.0, 1.0]`，两过程耦合）。
pub(super) fn sleep_pressure(fatigue: f32, phase: DayPhase) -> f32 {
    if !fatigue.is_finite() {
        return 0.0;
    }
    let thresh = circadian_sleep_fatigue_threshold(phase);
    let span = (thresh - ADENOSINE_PRESSURE_ONSET).max(1.0);
    let u = ((fatigue - ADENOSINE_PRESSURE_ONSET) / span).clamp(0.0, 1.0);
    u * u * (3.0 - 2.0 * u)
}

/// 昼夜节律与腺苷睡眠压力叠加后的自主动作权重倍率（`fatigue <= 35` 时退化为纯昼夜倍率）。
pub(in crate::behavior) fn sleep_action_factor(
    action: crate::behavior::AmbientAction,
    fatigue: f32,
    phase: DayPhase,
) -> f32 {
    use crate::behavior::AmbientAction as A;
    let p = sleep_pressure(fatigue, phase);
    let pf = match action {
        A::Yawn => 1.0 + 1.40 * p,
        A::Idle => 1.0 + 0.35 * p,
        A::Walk => 1.0 - 0.45 * p,
        A::Jump => 1.0 - 0.50 * p,
        A::Groom => 1.0 - 0.15 * p,
    };
    circadian_action_factor(action, phase) * pf
}

/// 结合腺苷睡眠压力与昼夜相位的睡前插播打哈欠概率百分比（上限 95%）。
pub(in crate::behavior) fn sleep_yawn_pct(fatigue: f32, phase: DayPhase) -> u64 {
    let boost = (35.0 * sleep_pressure(fatigue, phase)).round() as u64;
    circadian_sleep_yawn_pct(phase)
        .saturating_add(boost)
        .min(95)
}

/// 按疲劳压力与昼夜相位抽样单次小憩/入睡预算（毫秒）：高疲劳与深夜睡得更久，钳制在 1–18 分钟。
pub(in crate::behavior) fn roll_sleep_budget_ms(rand: u64, fatigue: f32, phase: DayPhase) -> u64 {
    let half = crate::behavior::SLEEP_MAX_MS / 2;
    let base = half + rand % half;
    let p = sleep_pressure(fatigue, phase);
    let phase_mult = match phase {
        DayPhase::LateNight => 1.15,
        DayPhase::Morning => 0.85,
        _ => 1.0,
    };
    let scaled = (base as f64 * f64::from((0.80 + 0.50 * p) * phase_mult)).round() as u64;
    scaled.clamp(
        crate::behavior::SLEEP_MIN_MS * 3,
        crate::behavior::SLEEP_MAX_MS * 3 / 2,
    )
}
