//! 社交电量迟滞状态机、性格对瞬时情绪的调制倍率与桌面微天气轻量联动因子。

use crate::affect::AffectChannel;
use crate::event::WeatherKind;

use super::tuning::BioTuning;
use super::{BodyState, clamp};

/// 单次连抚消耗时间上限（1 小时，防异常大 `dt` 溢出）。
const MAX_PET_DT_MS: u64 = 3_600_000;
/// 单次静置恢复时间上限（24 小时）。
const MAX_RECOVER_DT_MS: u64 = 86_400_000;
/// 迟滞边界浮点容差，避免 `f32` 累加在 `0.20` / `0.55` 处因 1 ULP 误差漏判跃迁。
const HYSTERESIS_EPS: f32 = 1e-6;

/// 社交电量状态机的迟滞跃迁事件（供行为层切入走开理毛与 `target = "bio"` 审计日志消费）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SocialTransition {
    /// 未发生疲劳态切换。
    None,
    /// 电量跌破进入阈值（默认 `<= 0.20`），进入过刺激疲劳态。
    EnteredFatigue,
    /// 电量恢复至解除阈值（默认 `>= 0.55`），退出过刺激疲劳态。
    Recovered,
}

impl SocialTransition {
    /// 稳定英文 `snake_case` 事件名。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::EnteredFatigue => "overstimulated_enter",
            Self::Recovered => "overstimulated_exit",
        }
    }
}

/// 社交电量（`social_battery`）迟滞状态机：防止连抚无限呼噜及阈值边界抖动。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SocialBattery {
    /// 当前剩余社交电量（`0.0..=1.0`，初始 `1.0`）。
    pub level: f32,
    /// 是否处于过刺激疲劳态（`<= 0.20` 进入，`>= 0.55` 才解除）。
    pub overstimulated: bool,
}

impl Default for SocialBattery {
    fn default() -> Self {
        Self {
            level: 1.0,
            overstimulated: false,
        }
    }
}

impl SocialBattery {
    /// 以指定电量与状态构造并按调参表对齐迟滞一致性。
    pub fn new(level: f32, overstimulated: bool, tuning: &BioTuning) -> Self {
        let mut battery = Self {
            level,
            overstimulated,
        };
        battery.sanitize(tuning);
        battery
    }

    /// 清洗非法浮点并维护迟滞区间一致性（处于 `(enter, exit)` 死区时保留原状态防抖动）。
    pub fn sanitize(&mut self, tuning: &BioTuning) {
        let t = tuning.sanitized();
        self.level = if self.level.is_finite() {
            self.level.clamp(0.0, 1.0)
        } else {
            1.0
        };
        if self.level <= t.social_enter_fatigue + HYSTERESIS_EPS {
            self.overstimulated = true;
        } else if self.level + HYSTERESIS_EPS >= t.social_exit_fatigue {
            self.overstimulated = false;
        }
    }

    /// 抚摸忍耐因子：高 `effective_softness` 与高 `trust` 放缓耗电，钳位至 `[0.65, 1.30]`。
    pub fn pet_tolerance_factor(effective_softness: f32, trust: f32) -> f32 {
        let soft_norm = (clamp(effective_softness) - 50.0) / 50.0;
        let trust_norm = (clamp(trust) - 50.0) / 50.0;
        (1.0 - 0.20 * soft_norm - 0.15 * trust_norm).clamp(0.65, 1.30)
    }

    /// 舒适区持续抚摸耗电（基础 `0.025/s` 乘以忍耐因子）。
    pub fn drain_petting(
        &mut self,
        dt_ms: u64,
        effective_softness: f32,
        trust: f32,
        tuning: &BioTuning,
    ) -> SocialTransition {
        let t = tuning.sanitized();
        let sec = dt_ms.min(MAX_PET_DT_MS) as f32 / 1000.0;
        let cost = t.social_pet_drain_per_sec
            * sec
            * Self::pet_tolerance_factor(effective_softness, trust);
        self.apply_drain(cost, &t)
    }

    /// 高频逗猫（拍爪 / 激光扑击）单次耗电（默认 `-0.06`）。
    pub fn drain_play(&mut self, tuning: &BioTuning) -> SocialTransition {
        let t = tuning.sanitized();
        self.apply_drain(t.social_play_cost, &t)
    }

    /// 扣除指定社交电量并按迟滞下阈判定是否进入过刺激疲劳态。
    pub fn apply_drain(&mut self, amount: f32, tuning: &BioTuning) -> SocialTransition {
        let t = tuning.sanitized();
        self.sanitize(&t);
        if !amount.is_finite() || amount <= 0.0 {
            return SocialTransition::None;
        }
        let was_over = self.overstimulated;
        self.level = (self.level - amount).clamp(0.0, 1.0);
        if !was_over && self.level <= t.social_enter_fatigue + HYSTERESIS_EPS {
            self.overstimulated = true;
            SocialTransition::EnteredFatigue
        } else {
            SocialTransition::None
        }
    }

    /// 无接触静置自然恢复（清醒每分钟 `0.15`，睡眠双倍）；回升至 `>= 0.55` 前绝不提前解除疲劳态。
    pub fn recover(
        &mut self,
        state: BodyState,
        dt_ms: u64,
        tuning: &BioTuning,
    ) -> SocialTransition {
        let t = tuning.sanitized();
        self.sanitize(&t);
        if dt_ms == 0 {
            return SocialTransition::None;
        }
        let mins = dt_ms.min(MAX_RECOVER_DT_MS) as f32 / 60_000.0;
        let mult = match state {
            BodyState::Awake => 1.0,
            BodyState::Sleeping => t.social_sleep_recover_mult,
        };
        let was_over = self.overstimulated;
        self.level = (self.level + t.social_recover_per_min * mult * mins).clamp(0.0, 1.0);
        if was_over && self.level + HYSTERESIS_EPS >= t.social_exit_fatigue {
            self.overstimulated = false;
            SocialTransition::Recovered
        } else {
            SocialTransition::None
        }
    }

    /// 供长离线（Tier 2–4）回满社交电量并解除疲劳态。
    pub fn restore_full(&mut self) {
        self.level = 1.0;
        self.overstimulated = false;
    }
}

/// `boldness` 与 `effective_softness` 对瞬时三元情绪 `Affect` 的调制倍率表（§4.2）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AffectModulation {
    /// `Fear` 脉冲幅度倍率：`1.0 - 0.35 * bold_norm`（`[0.65, 1.35]`）。
    pub fear_impulse_mult: f32,
    /// `Fear` 半衰期缩放：`1.0 - 0.25 * bold_norm`（`[0.75, 1.25]`）。
    pub fear_half_life_mult: f32,
    /// `Anger` 脉冲幅度倍率：`1.0 - 0.30 * soft_norm`（`[0.70, 1.30]`）。
    pub anger_impulse_mult: f32,
    /// `Joy` 脉冲幅度倍率：`1.0 + 0.20 * soft_norm`（`[0.80, 1.20]`）。
    pub joy_impulse_mult: f32,
}

impl Default for AffectModulation {
    fn default() -> Self {
        Self::from_traits(50.0, 50.0)
    }
}

impl AffectModulation {
    /// 由胆量 `boldness` 与有效性格软度 `effective_softness`（均 `0..=100`）派生情绪调制倍率。
    pub fn from_traits(boldness: f32, effective_softness: f32) -> Self {
        let bold_norm = (clamp(boldness) - 50.0) / 50.0;
        let soft_norm = (clamp(effective_softness) - 50.0) / 50.0;
        Self {
            fear_impulse_mult: (1.0 - 0.35 * bold_norm).clamp(0.65, 1.35),
            fear_half_life_mult: (1.0 - 0.25 * bold_norm).clamp(0.75, 1.25),
            anger_impulse_mult: (1.0 - 0.30 * soft_norm).clamp(0.70, 1.30),
            joy_impulse_mult: (1.0 + 0.20 * soft_norm).clamp(0.80, 1.20),
        }
    }

    /// 按通道缩放原始情绪脉冲；非有限输入安全归零。
    pub fn scale_impulse(self, channel: AffectChannel, raw_delta: f32) -> f32 {
        if !raw_delta.is_finite() {
            return 0.0;
        }
        let mult = match channel {
            AffectChannel::Joy => self.joy_impulse_mult,
            AffectChannel::Fear => self.fear_impulse_mult,
            AffectChannel::Anger => self.anger_impulse_mult,
        };
        raw_delta * mult
    }
}

/// 桌面微天气对生理睡眠压力、活泼度与行为涌现权重的轻量联动因子（§4.4）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WeatherBioModifiers {
    /// 附加至 `sleep_pressure` 的偏移量（阴雨/下雪 `+0.10`）。
    pub sleep_pressure_offset: f32,
    /// `CozyNest` 涌现权重倍率（阴雨/下雪 `1.35×`）。
    pub cozy_nest_weight_mult: f32,
    /// `Sunbath` 涌现权重倍率（阴雨/下雪 `0.20×`，晴朗/暖阳 `1.30×`）。
    pub sunbath_weight_mult: f32,
    /// `Walk` / `Jump` 轻度收敛倍率（阴雨/下雪 `0.88×`）。
    pub mobility_weight_mult: f32,
    /// 附加至 `effective_lively` 的微调值（晴朗/暖阳 `+3.0`）。
    pub lively_offset: f32,
}

impl Default for WeatherBioModifiers {
    fn default() -> Self {
        Self::NEUTRAL
    }
}

impl WeatherBioModifiers {
    /// 中性无偏置因子（如秋风落叶）。
    pub const NEUTRAL: Self = Self {
        sleep_pressure_offset: 0.0,
        cozy_nest_weight_mult: 1.0,
        sunbath_weight_mult: 1.0,
        mobility_weight_mult: 1.0,
        lively_offset: 0.0,
    };

    /// 按微天气枚举返回对应的轻量联动因子表。
    pub const fn for_weather(weather: WeatherKind) -> Self {
        match weather {
            WeatherKind::Rain | WeatherKind::Snow => Self {
                sleep_pressure_offset: 0.10,
                cozy_nest_weight_mult: 1.35,
                sunbath_weight_mult: 0.20,
                mobility_weight_mult: 0.88,
                lively_offset: 0.0,
            },
            WeatherKind::Clear | WeatherKind::Sunbeam => Self {
                sleep_pressure_offset: 0.0,
                cozy_nest_weight_mult: 1.0,
                sunbath_weight_mult: 1.30,
                mobility_weight_mult: 1.0,
                lively_offset: 3.0,
            },
            WeatherKind::Leaves => Self::NEUTRAL,
        }
    }
}
