//! Phase 2 T6 调试面板「计算型指南」天数估算器：基于实时生理状态与 `BioTuning` 估算日维持热量及变圆、变胖、变瘦、解锁露肚皮天数。

use super::tuning::BioTuning;

/// 默认单顿主食热量（`FoodKind::Meal`，单位 `kcal`）。
pub const DEFAULT_MEAL_KCAL: f32 = 110.0;
/// 默认单条猫条热量（`FoodKind::TreatTube`，单位 `kcal`）。
pub const DEFAULT_TREAT_TUBE_KCAL: f32 = 32.0;
/// 默认指南场景：每日额外多喂猫条条数。
pub const DEFAULT_GUIDE_EXTRA_TREATS_PER_DAY: u32 = 3;
/// 默认指南场景：控食加陪玩形成的日热量赤字（`kcal/天`）。
pub const DEFAULT_GUIDE_DIET_DEFICIT_KCAL: f32 = 75.0;

/// 肉眼进入圆润区的体脂阈值（与 Phase 0 仿真标尺一致）。
pub const ROUND_ZONE_BODY_FAT: f32 = 45.0;
/// 进入重度圆润（`Chubby`）的体脂阈值。
pub const CHUBBY_BODY_FAT: f32 = 70.0;
/// 减肥回归标准精壮边界的体脂目标。
pub const SLIM_TARGET_BODY_FAT: f32 = 35.0;
/// 信任解锁露肚皮的阈值（与 Phase 2 §5.1 一致）。
pub const BELLY_UNLOCK_TRUST: f32 = 78.0;

/// 天数估算结果：区分已达成、有限天数为正整数与当前条件不可达。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EstimateDays {
    /// 当前状态已经满足目标阈值。
    AlreadyReached,
    /// 按当前参数与假设节奏预计所需最少整数天（向上取整，至少 1 天）。
    Days(u32),
    /// 当前速率或热量差为零/反向，无法到达目标。
    Unreachable,
}

impl EstimateDays {
    /// 若为有限天数，返回对应天数值。
    pub const fn days(self) -> Option<u32> {
        match self {
            Self::Days(d) => Some(d),
            Self::AlreadyReached | Self::Unreachable => None,
        }
    }
}

/// 「计算型指南」估算器的纯输入快照。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BioGuideInput {
    /// 当前体脂 `0.0..=100.0`。
    pub body_fat: f32,
    /// 当前信任度 `0.0..=100.0`。
    pub trust: f32,
    /// 当前每小时静息基础代谢（`kcal/h`）。
    pub bmr_per_hour: f32,
    /// 当日或预期日均活动额外消耗（`kcal/天`）。
    pub daily_active_kcal: f32,
    /// 单顿主食热量参考（默认 `110.0 kcal`）。
    pub meal_kcal: f32,
    /// 单条猫条热量参考（默认 `32.0 kcal`）。
    pub treat_tube_kcal: f32,
    /// 变胖速算假设的每日额外猫条条数（默认 `3`）。
    pub extra_treats_per_day: u32,
    /// 变瘦速算假设的每日净热量赤字（默认 `75.0 kcal/天`）。
    pub diet_deficit_kcal_per_day: f32,
    /// 当前生效的内存参数覆盖（内部会自动执行安全钳制）。
    pub tuning: BioTuning,
}

impl Default for BioGuideInput {
    fn default() -> Self {
        Self {
            body_fat: 30.0,
            trust: 35.0,
            bmr_per_hour: 9.0,
            daily_active_kcal: 0.0,
            meal_kcal: DEFAULT_MEAL_KCAL,
            treat_tube_kcal: DEFAULT_TREAT_TUBE_KCAL,
            extra_treats_per_day: DEFAULT_GUIDE_EXTRA_TREATS_PER_DAY,
            diet_deficit_kcal_per_day: DEFAULT_GUIDE_DIET_DEFICIT_KCAL,
            tuning: BioTuning::default(),
        }
    }
}

/// 「计算型指南」估算输出：包含结构化数值结果与可直接渲染的中文速算文案。
#[derive(Debug, Clone, PartialEq)]
pub struct BioGuideEstimate {
    /// 当前日维持总热量（`kcal/天`）。
    pub daily_maintenance_kcal: f32,
    /// 折合每日主食顿数。
    pub maintenance_meals_per_day: f32,
    /// 当前生效的成长节奏倍率。
    pub growth_pace: f32,
    /// 变胖速算采用的每日额外猫条条数。
    pub extra_treats_per_day: u32,
    /// 预计进入圆润区（`body_fat >= 45`）的天数。
    pub days_to_round_zone: EstimateDays,
    /// 预计进入重度圆润（`body_fat >= 70`）的天数。
    pub days_to_chubby: EstimateDays,
    /// 预计回落至标准体态（`body_fat <= 35`）的天数。
    pub days_to_slim_down: EstimateDays,
    /// 距信任解锁露肚皮（`trust >= 78`）最快还需天数。
    pub days_to_unlock_belly: EstimateDays,
}

impl BioGuideEstimate {
    /// 生成调试面板只读遥测区的速算指引行。
    pub fn summary_lines(&self) -> Vec<String> {
        let mut lines = Vec::with_capacity(4);
        lines.push(format!(
            "当前日维持热量 ≈ {:.0} kcal（≈ {:.1} 顿主食）",
            self.daily_maintenance_kcal, self.maintenance_meals_per_day
        ));

        match self.days_to_round_zone {
            EstimateDays::AlreadyReached => match self.days_to_chubby {
                EstimateDays::AlreadyReached => {
                    lines.push("当前体脂已处于重度圆润区（>= 70）".to_string());
                }
                EstimateDays::Days(days) => {
                    lines.push(format!(
                        "当前已进入圆润区；按 {:.1}× 节奏每天多喂 {} 条猫条约 {} 天达重度圆润",
                        self.growth_pace, self.extra_treats_per_day, days
                    ));
                }
                EstimateDays::Unreachable => {
                    lines.push("当前已进入圆润区，额外热量盈余为 0 不会继续变胖".to_string());
                }
            },
            EstimateDays::Days(days) => {
                lines.push(format!(
                    "按当前 {:.1}× 节奏，每天多喂 {} 条猫条约 {} 天进入圆润区",
                    self.growth_pace, self.extra_treats_per_day, days
                ));
            }
            EstimateDays::Unreachable => {
                lines.push("额外热量盈余为 0，按当前假设不会进入圆润区".to_string());
            }
        }

        match self.days_to_slim_down {
            EstimateDays::AlreadyReached => {
                lines.push("当前体脂已处于标准或精壮区（<= 35）".to_string());
            }
            EstimateDays::Days(days) => {
                lines.push(format!(
                    "按当前 {:.1}× 节奏控食并保持陪玩，约 {} 天回落至标准体态",
                    self.growth_pace, days
                ));
            }
            EstimateDays::Unreachable => {
                lines.push("当前未设置日热量赤字，暂无法估算变瘦天数".to_string());
            }
        }

        match self.days_to_unlock_belly {
            EstimateDays::AlreadyReached => {
                lines.push("已达到露肚皮信任门槛（trust >= 78）".to_string());
            }
            EstimateDays::Days(days) => {
                lines.push(format!("距解锁露肚皮最快还需 {days} 天"));
            }
            EstimateDays::Unreachable => {
                lines.push("单日信任上限无效，暂无法估算解锁天数".to_string());
            }
        }

        lines
    }
}

/// 根据实时生理参数与内存 `BioTuning` 执行「计算型指南」天数速算。
pub fn estimate_bio_guide(input: &BioGuideInput) -> BioGuideEstimate {
    let tuning = input.tuning.sanitized();
    let body_fat = clamp_finite(input.body_fat, 0.0, 100.0, 30.0);
    let trust = clamp_finite(input.trust, 0.0, 100.0, 35.0);
    let bmr_per_hour = clamp_finite(input.bmr_per_hour, 0.0, 200.0, 9.0);
    let daily_active_kcal = clamp_finite(input.daily_active_kcal, 0.0, 2000.0, 0.0);
    let meal_kcal = positive_or_default(input.meal_kcal, DEFAULT_MEAL_KCAL);
    let treat_tube_kcal = positive_or_default(input.treat_tube_kcal, DEFAULT_TREAT_TUBE_KCAL);
    let diet_deficit = clamp_finite(input.diet_deficit_kcal_per_day, 0.0, 2000.0, 0.0);

    let daily_maintenance_kcal = bmr_per_hour * 24.0 + daily_active_kcal;
    let maintenance_meals_per_day = daily_maintenance_kcal / meal_kcal;

    let daily_surplus_kcal = (input.extra_treats_per_day as f32) * treat_tube_kcal;
    let days_to_round_zone =
        estimate_fat_gain_days(body_fat, ROUND_ZONE_BODY_FAT, daily_surplus_kcal, &tuning);
    let days_to_chubby =
        estimate_fat_gain_days(body_fat, CHUBBY_BODY_FAT, daily_surplus_kcal, &tuning);
    let days_to_slim_down =
        estimate_fat_loss_days(body_fat, SLIM_TARGET_BODY_FAT, diet_deficit, &tuning);
    let days_to_unlock_belly = estimate_trust_unlock_days(trust, &tuning);

    BioGuideEstimate {
        daily_maintenance_kcal,
        maintenance_meals_per_day,
        growth_pace: tuning.growth_pace,
        extra_treats_per_day: input.extra_treats_per_day,
        days_to_round_zone,
        days_to_chubby,
        days_to_slim_down,
        days_to_unlock_belly,
    }
}

/// 估算在给定每日净热量盈余（`kcal/天`）下，体脂从 `current_fat` 升至 `target_fat` 所需天数。
pub fn estimate_fat_gain_days(
    current_fat: f32,
    target_fat: f32,
    daily_surplus_kcal: f32,
    tuning: &BioTuning,
) -> EstimateDays {
    let fat = clamp_finite(current_fat, 0.0, 100.0, 30.0);
    let target = clamp_finite(target_fat, 0.0, 100.0, ROUND_ZONE_BODY_FAT);
    if fat >= target {
        return EstimateDays::AlreadyReached;
    }
    if !daily_surplus_kcal.is_finite() || daily_surplus_kcal <= 0.0 {
        return EstimateDays::Unreachable;
    }
    let clean = tuning.sanitized();
    let kcal_per_unit = clean.effective_fat_gain_kcal_per_unit();
    let raw_daily_gain = daily_surplus_kcal / kcal_per_unit;
    let effective_daily_gain = raw_daily_gain.min(clean.effective_daily_fat_gain_cap());
    ceil_days(target - fat, effective_daily_gain)
}

/// 估算在给定每日净热量赤字（`kcal/天`）下，体脂从 `current_fat` 降至 `target_fat` 所需天数。
pub fn estimate_fat_loss_days(
    current_fat: f32,
    target_fat: f32,
    daily_deficit_kcal: f32,
    tuning: &BioTuning,
) -> EstimateDays {
    let fat = clamp_finite(current_fat, 0.0, 100.0, 30.0);
    let target = clamp_finite(target_fat, 0.0, 100.0, SLIM_TARGET_BODY_FAT);
    if fat <= target {
        return EstimateDays::AlreadyReached;
    }
    if !daily_deficit_kcal.is_finite() || daily_deficit_kcal <= 0.0 {
        return EstimateDays::Unreachable;
    }
    let clean = tuning.sanitized();
    let kcal_per_unit = clean.effective_fat_burn_kcal_per_unit();
    let raw_daily_loss = daily_deficit_kcal / kcal_per_unit;
    let effective_daily_loss = raw_daily_loss.min(clean.effective_daily_fat_loss_cap());
    ceil_days(fat - target, effective_daily_loss)
}

/// 估算距信任解锁露肚皮（`trust >= 78.0`）最快还需天数。
pub fn estimate_trust_unlock_days(current_trust: f32, tuning: &BioTuning) -> EstimateDays {
    let trust = clamp_finite(current_trust, 0.0, 100.0, 35.0);
    if trust >= BELLY_UNLOCK_TRUST {
        return EstimateDays::AlreadyReached;
    }
    let daily_cap = tuning.sanitized().effective_trust_daily_cap();
    ceil_days(BELLY_UNLOCK_TRUST - trust, daily_cap)
}

fn ceil_days(remaining: f32, rate_per_day: f32) -> EstimateDays {
    if !remaining.is_finite() || remaining <= 0.0 {
        return EstimateDays::AlreadyReached;
    }
    if !rate_per_day.is_finite() || rate_per_day <= 0.0 {
        return EstimateDays::Unreachable;
    }
    let raw = (remaining / rate_per_day).ceil();
    if !raw.is_finite() || raw <= 0.0 {
        EstimateDays::Unreachable
    } else if raw >= u32::MAX as f32 {
        EstimateDays::Days(u32::MAX)
    } else {
        EstimateDays::Days((raw as u32).max(1))
    }
}

fn clamp_finite(value: f32, min: f32, max: f32, default: f32) -> f32 {
    if value.is_finite() {
        value.clamp(min, max)
    } else {
        default
    }
}

fn positive_or_default(value: f32, default: f32) -> f32 {
    if value.is_finite() && value > 0.0 {
        value
    } else {
        default
    }
}
