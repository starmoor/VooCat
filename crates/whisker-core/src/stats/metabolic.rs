//! 基础代谢（BMR）、能量结余缓冲池与非对称体成分转化求解器，含体脂三段非线性气质曲线。

use super::tuning::BioTuning;
use super::{CatProfile, clamp, sanitize_age};

/// 滑动 24h 窗口的按小时分桶数量。
const ROLLING_HOURS: usize = 24;
/// 单小时毫秒数。
const HOUR_MS: u64 = 3_600_000;
/// 单次代谢步进时间上限（1 年）。
const MAX_METABOLIC_STEP_MS: u64 = 366 * 86_400_000;
/// 活跃运动消耗单小时槽位安全上限（防异常溢出）。
const MAX_SLOT_ACTIVE_KCAL: f32 = 500.0;

/// 行为活动代谢强度分档（与 `behavior` 层解耦，供上层行为映射到对应耗能倍率）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum ActivityLevel {
    /// 睡眠 / 入窝蜷睡（`0.72×`）。
    Resting,
    /// 待机 / 理毛 / 打哈欠 / 晒太阳 / 观望 / 呼吸引导（`1.00×`）。
    #[default]
    Calm,
    /// 行走 / 敲键盘 / 伸懒腰 / 踩奶 / 迎接 / 蹭人（`1.35×`）。
    Moderate,
    /// 跳跃 / 追光标 / 扑击 / 激光 / 毛线球 / 纸箱 / 猫抓板 / 逗手（`2.10×`）。
    Vigorous,
}

impl ActivityLevel {
    /// 对应 `BIO_RESONANCE_PHASE1.md` §3.2 的行为活动消耗倍率。
    pub const fn multiplier(self) -> f32 {
        match self {
            Self::Resting => 0.72,
            Self::Calm => 1.00,
            Self::Moderate => 1.35,
            Self::Vigorous => 2.10,
        }
    }

    /// 稳定英文 `snake_case` 标签。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Resting => "resting",
            Self::Calm => "calm",
            Self::Moderate => "moderate",
            Self::Vigorous => "vigorous",
        }
    }
}

/// 代谢求解器后端：Phase 1 启用标量热量求解器，预留 Phase 3 多底物求解器扩展槽位。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum MetabolicSolver {
    /// Phase 1 现行标量热量求解器（`kcal` 结余池 + 非对称囤脂/燃脂/增肌）。
    #[default]
    Scalar,
    /// Phase 3 预留多底物求解器接口（糖原/脂质/氨基酸 + 渗透压）；当前等价走标量通路。
    Substrate,
}

impl MetabolicSolver {
    /// 稳定英文 `snake_case` 标识。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Scalar => "scalar",
            Self::Substrate => "substrate",
        }
    }
}

/// 瘦体重/肌肉对基础代谢的加成因子：`0.80 + 0.0057 * muscle`（`muscle = 35` 时约 `1.00`，`100` 时达 `1.37`）。
pub fn lean_factor(muscle: f32) -> f32 {
    0.80 + 0.0057 * clamp(muscle)
}

/// 年龄基础代谢曲线：`2..=12m` 从 `1.35 -> 1.08`，`12..=84m` 从 `1.08 -> 0.98`，`84..=240m` 从 `0.98 -> 0.80`。
pub fn age_bmr_factor(age_months: f32) -> f32 {
    let age = sanitize_age(age_months);
    if age <= 12.0 {
        let t = ((age - 2.0) / 10.0).clamp(0.0, 1.0);
        1.35 - 0.27 * t
    } else if age <= 84.0 {
        let t = ((age - 12.0) / 72.0).clamp(0.0, 1.0);
        1.08 - 0.10 * t
    } else {
        let t = ((age - 84.0) / 156.0).clamp(0.0, 1.0);
        0.98 - 0.18 * t
    }
}

/// 计算每小时静息基础代谢率（`kcal/h`）：综合肌肉、月龄、品种、性别、代谢稳态与基因。
pub fn bmr_per_hour(profile: &CatProfile, muscle: f32, tuning: &BioTuning) -> f32 {
    let t = tuning.sanitized();
    t.bmr_base_kcal_per_hour
        * lean_factor(muscle)
        * age_bmr_factor(profile.age_months)
        * profile.bmr_multiplier()
}

/// 计算计步器增量对应的额外热量消耗（每 100 步默认 `+0.8 kcal`）。
pub fn steps_burn_kcal(steps_delta: u32, tuning: &BioTuning) -> f32 {
    let t = tuning.sanitized();
    (steps_delta as f32 / 100.0) * t.kcal_per_100_steps
}

/// 完整活动步进输入参数包。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MetabolicActivityInput<'a> {
    pub profile: &'a CatProfile,
    pub body_fat: f32,
    pub muscle: f32,
    pub activity: ActivityLevel,
    /// 本步从胃排空流入的能量（kcal）。
    pub drained_kcal: f32,
    /// 本步新增猫步数。
    pub steps_delta: u32,
    /// 额外记录的离散运动刺激能耗（如单次跳跃/扑击，kcal）。
    pub extra_active_kcal: f32,
    pub dt_ms: u64,
}

/// 单次代谢求解步进的输出变化量（由上层写入 `Stats` 并记录 `target = "bio"` 摘要日志）。
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct MetabolicStepOutcome {
    pub body_fat_delta: f32,
    pub muscle_delta: f32,
    pub health_delta: f32,
    pub drained_kcal: f32,
    pub burn_kcal: f32,
    /// 本步实际完成转化的能量绝对值（kcal）；死区内严格为 `0.0`。
    pub converted_kcal: f32,
    /// 步进结束后的能量结余池（kcal）。
    pub energy_balance: f32,
    /// 本步静息基础代谢率（`kcal/h`，直接走流量步进时为 `0.0`）。
    pub bmr_per_hour: f32,
}

/// 能量结余池与滑动 24h 非对称体脂上限守卫（L1/L3 协同内核）。
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct MetabolicTracker {
    /// 能量结余缓冲池（默认钳位 `[-300.0, +300.0] kcal`）。
    pub energy_balance: f32,
    /// 当前启用的代谢求解器后端。
    pub solver: MetabolicSolver,
    /// 滑动 24h 按小时分桶的体脂净变化记录。
    hourly_fat_deltas: [f32; ROLLING_HOURS],
    /// 滑动 24h 按小时分桶的活跃运动消耗记录（Phase 4 `pending_muscle_stimulus` 前身）。
    hourly_active_kcal: [f32; ROLLING_HOURS],
    current_slot: usize,
    slot_elapsed_ms: u64,
}

impl MetabolicTracker {
    /// 构建指定初始能量结余与求解器的追踪器并执行清洗。
    pub fn new(energy_balance: f32, solver: MetabolicSolver, tuning: &BioTuning) -> Self {
        let mut tracker = Self {
            energy_balance,
            solver,
            ..Self::default()
        };
        tracker.sanitize(tuning);
        tracker
    }

    /// 清洗能量结余与滑动窗口内部状态，消除 `NaN`/`Inf` 与越界值。
    pub fn sanitize(&mut self, tuning: &BioTuning) {
        let t = tuning.sanitized();
        let limit = t.energy_balance_limit_kcal;
        self.energy_balance = if self.energy_balance.is_finite() {
            self.energy_balance.clamp(-limit, limit)
        } else {
            0.0
        };
        for slot in &mut self.hourly_fat_deltas {
            if !slot.is_finite() {
                *slot = 0.0;
            }
        }
        for slot in &mut self.hourly_active_kcal {
            if slot.is_finite() {
                *slot = slot.clamp(0.0, MAX_SLOT_ACTIVE_KCAL);
            } else {
                *slot = 0.0;
            }
        }
        if self.current_slot >= ROLLING_HOURS {
            self.current_slot = 0;
        }
        self.slot_elapsed_ms = self.slot_elapsed_ms.min(HOUR_MS);
    }

    /// 当前滑动 24h 窗口内累计的净体脂变化量。
    pub fn rolling_24h_fat_delta(&self) -> f32 {
        self.hourly_fat_deltas
            .iter()
            .copied()
            .filter(|v| v.is_finite())
            .sum()
    }

    /// 当前滑动 24h 窗口内累计的活跃运动能耗（kcal）。
    pub fn daily_active_kcal(&self) -> f32 {
        self.hourly_active_kcal
            .iter()
            .copied()
            .filter(|v| v.is_finite())
            .sum()
    }

    /// 记录一次活跃运动能耗（如陪玩/跳窗），用于判定盈余热量是否优先增肌分流。
    pub fn record_active_kcal(&mut self, kcal: f32) {
        if !kcal.is_finite() || kcal <= 0.0 {
            return;
        }
        if self.current_slot >= ROLLING_HOURS {
            self.current_slot = 0;
        }
        let slot = &mut self.hourly_active_kcal[self.current_slot];
        let base = if slot.is_finite() { *slot } else { 0.0 };
        *slot = (base + kcal).clamp(0.0, MAX_SLOT_ACTIVE_KCAL);
    }

    /// 向能量结余池直接记入一笔净热量（例如自主觅食兜底或离线消化入账）。
    pub fn add_energy_kcal(&mut self, delta_kcal: f32, tuning: &BioTuning) {
        self.sanitize(tuning);
        if !delta_kcal.is_finite() {
            return;
        }
        let limit = tuning.sanitized().energy_balance_limit_kcal;
        self.energy_balance = (self.energy_balance + delta_kcal).clamp(-limit, limit);
    }

    /// 清空 24h 滑动窗口统计（例如长假离线回归重置日额度）。
    pub fn reset_rolling_window(&mut self) {
        self.hourly_fat_deltas = [0.0; ROLLING_HOURS];
        self.hourly_active_kcal = [0.0; ROLLING_HOURS];
        self.current_slot = 0;
        self.slot_elapsed_ms = 0;
    }

    /// 结合档案、行为活动倍率与计步增量推进一次完整代谢步进。
    pub fn step_activity(
        &mut self,
        input: MetabolicActivityInput<'_>,
        tuning: &BioTuning,
    ) -> MetabolicStepOutcome {
        let t = tuning.sanitized();
        let bmr = bmr_per_hour(input.profile, input.muscle, &t);
        let dt_clamped = input.dt_ms.min(MAX_METABOLIC_STEP_MS);
        let hours = dt_clamped as f32 / HOUR_MS as f32;
        let mult = input.activity.multiplier();
        let step_kcal = steps_burn_kcal(input.steps_delta, &t);
        let burn_kcal = bmr * mult * hours + step_kcal;

        let active_burn = match input.activity {
            ActivityLevel::Vigorous => bmr * (mult - 1.0) * hours + step_kcal,
            ActivityLevel::Moderate => bmr * (mult - 1.0) * hours + step_kcal,
            ActivityLevel::Resting | ActivityLevel::Calm => step_kcal,
        };
        let extra = if input.extra_active_kcal.is_finite() {
            input.extra_active_kcal.max(0.0)
        } else {
            0.0
        };
        self.record_active_kcal(active_burn + extra);

        let mut outcome = self.step_with_flows(
            input.body_fat,
            input.muscle,
            input.drained_kcal,
            burn_kcal,
            dt_clamped,
            &t,
        );
        outcome.bmr_per_hour = bmr;
        outcome
    }

    /// 按显式流入热量 `drained_kcal` 与消耗热量 `burn_kcal` 推进非对称体成分转化。
    pub fn step_with_flows(
        &mut self,
        body_fat: f32,
        muscle: f32,
        drained_kcal: f32,
        burn_kcal: f32,
        dt_ms: u64,
        tuning: &BioTuning,
    ) -> MetabolicStepOutcome {
        let t = tuning.sanitized();
        self.sanitize(&t);

        let drained = if drained_kcal.is_finite() {
            drained_kcal.max(0.0)
        } else {
            0.0
        };
        let burn = if burn_kcal.is_finite() {
            burn_kcal.max(0.0)
        } else {
            0.0
        };
        let total_dt = dt_ms.min(MAX_METABOLIC_STEP_MS);
        if total_dt == 0 {
            let limit = t.energy_balance_limit_kcal;
            self.energy_balance = (self.energy_balance + drained - burn).clamp(-limit, limit);
            return MetabolicStepOutcome {
                drained_kcal: drained,
                burn_kcal: burn,
                energy_balance: self.energy_balance,
                ..MetabolicStepOutcome::default()
            };
        }

        let mut cur_fat = clamp(body_fat);
        let mut cur_muscle = clamp(muscle);
        let mut total_fat_delta = 0.0_f32;
        let mut total_muscle_delta = 0.0_f32;
        let mut total_health_delta = 0.0_f32;
        let mut total_converted = 0.0_f32;

        let mut remaining = total_dt;
        while remaining > 0 {
            let sub_dt = remaining.min(HOUR_MS);
            remaining -= sub_dt;
            let weight = sub_dt as f64 / total_dt as f64;
            let sub_drained = (f64::from(drained) * weight) as f32;
            let sub_burn = (f64::from(burn) * weight) as f32;

            let (df, dm, dh, conv) =
                self.step_scalar_substep(cur_fat, cur_muscle, sub_drained, sub_burn, sub_dt, &t);
            cur_fat = (cur_fat + df).clamp(0.0, 100.0);
            cur_muscle = (cur_muscle + dm).clamp(0.0, 100.0);
            total_fat_delta += df;
            total_muscle_delta += dm;
            total_health_delta += dh;
            total_converted += conv;
        }

        MetabolicStepOutcome {
            body_fat_delta: total_fat_delta,
            muscle_delta: total_muscle_delta,
            health_delta: total_health_delta,
            drained_kcal: drained,
            burn_kcal: burn,
            converted_kcal: total_converted,
            energy_balance: self.energy_balance,
            bmr_per_hour: 0.0,
        }
    }

    fn advance_slot_if_full(&mut self) {
        if self.slot_elapsed_ms >= HOUR_MS {
            self.current_slot = (self.current_slot + 1) % ROLLING_HOURS;
            self.hourly_fat_deltas[self.current_slot] = 0.0;
            self.hourly_active_kcal[self.current_slot] = 0.0;
            self.slot_elapsed_ms -= HOUR_MS;
        }
    }

    fn step_scalar_substep(
        &mut self,
        body_fat: f32,
        muscle: f32,
        drained_kcal: f32,
        burn_kcal: f32,
        sub_dt_ms: u64,
        t: &BioTuning,
    ) -> (f32, f32, f32, f32) {
        // Phase 3 切换到 Substrate 时可在此分派多底物求解器，当前统一走标量等价通路。
        let _solver = self.solver;
        self.advance_slot_if_full();

        let limit = t.energy_balance_limit_kcal;
        self.energy_balance = (self.energy_balance + drained_kcal - burn_kcal).clamp(-limit, limit);

        let deadband = t.energy_deadband_kcal;
        let hours = sub_dt_ms as f64 / HOUR_MS as f64;
        // 连续精确指数衰减：1 小时恰好等于 conversion_fraction_per_hour，任意子步拆分结果一致。
        let frac = (1.0 - (1.0 - f64::from(t.conversion_fraction_per_hour)).powf(hours))
            .clamp(0.0, 1.0) as f32;

        let rolling_24h = self.rolling_24h_fat_delta();
        let (fat_delta, muscle_delta, health_delta, used_kcal) = if self.energy_balance > deadband {
            let excess = self.energy_balance - deadband;
            let target_kcal = excess * frac;
            let active_divert = self.daily_active_kcal() >= t.active_muscle_threshold_kcal;
            let muscle_kcal = if active_divert {
                target_kcal * t.muscle_diversion_ratio
            } else {
                0.0
            };
            let fat_kcal = target_kcal - muscle_kcal;

            let raw_fat = fat_kcal / t.kcal_per_fat_gain;
            let max_gain = (t.daily_fat_gain_cap - rolling_24h)
                .max(0.0)
                .min((100.0 - body_fat).max(0.0));
            let actual_fat = raw_fat.min(max_gain);

            let raw_muscle = muscle_kcal / t.kcal_per_muscle_gain;
            let actual_muscle = raw_muscle.min((100.0 - muscle).max(0.0));

            let used = actual_fat * t.kcal_per_fat_gain + actual_muscle * t.kcal_per_muscle_gain;
            self.energy_balance = (self.energy_balance - used).clamp(-limit, limit);
            (actual_fat, actual_muscle, 0.0, used)
        } else if self.energy_balance < -deadband {
            let deficit = -self.energy_balance - deadband;
            let target_kcal = deficit * frac;
            let low_fat = body_fat < t.low_fat_muscle_threshold;
            let muscle_kcal = if low_fat {
                target_kcal * t.low_fat_muscle_loss_ratio
            } else {
                0.0
            };
            let fat_kcal = target_kcal - muscle_kcal;

            let raw_fat_loss = fat_kcal / t.kcal_per_fat_burn;
            let max_loss = (t.daily_fat_loss_cap + rolling_24h)
                .max(0.0)
                .min(body_fat.max(0.0));
            let actual_fat_loss = raw_fat_loss.min(max_loss);

            let raw_muscle_loss = muscle_kcal / t.kcal_per_muscle_gain;
            let actual_muscle_loss = raw_muscle_loss.min(muscle.max(0.0));

            let used =
                actual_fat_loss * t.kcal_per_fat_burn + actual_muscle_loss * t.kcal_per_muscle_gain;
            self.energy_balance = (self.energy_balance + used).clamp(-limit, limit);
            let health_drag = if low_fat {
                -(actual_muscle_loss * 0.5)
            } else {
                0.0
            };
            (-actual_fat_loss, -actual_muscle_loss, health_drag, used)
        } else {
            (0.0, 0.0, 0.0, 0.0)
        };

        self.hourly_fat_deltas[self.current_slot] += fat_delta;
        self.slot_elapsed_ms += sub_dt_ms;
        (fat_delta, muscle_delta, health_delta, used_kcal)
    }
}

/// 体脂率三段非线性气质分区（对应 `BIO_RESONANCE_PHASE1.md` §4.1）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BodyFatZone {
    /// 精壮硬朗区（`< 35`）：低脂高敏捷、边界鲜明独立。
    LeanAthletic,
    /// 圆润甜点区（`35..=70`）：内分泌温和、脾气软化好 rua。
    PlumpSweetSpot,
    /// 重度肥胖拐点（`> 70`）：热负荷与代谢负担显现，活泼陡降、软度不再上升。
    HeavyObese,
}

impl BodyFatZone {
    /// 按体脂率划分三段分区。
    pub fn from_body_fat(body_fat: f32) -> Self {
        let fat = clamp(body_fat);
        if fat < 35.0 {
            Self::LeanAthletic
        } else if fat <= 70.0 {
            Self::PlumpSweetSpot
        } else {
            Self::HeavyObese
        }
    }

    /// 稳定英文 `snake_case` 键名。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::LeanAthletic => "lean_athletic",
            Self::PlumpSweetSpot => "plump_sweet_spot",
            Self::HeavyObese => "heavy_obese",
        }
    }
}

/// 体脂三段 Hermite 平滑曲线输出包。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FatCurveEffect {
    pub zone: BodyFatZone,
    /// 对 `effective_lively` 的偏置（`+4.0` 递减至 `-34.0`）。
    pub lively_delta: f32,
    /// 对 `effective_softness` 的偏置（`-12.0` 升至 `fat=60` 峰值 `+22.0`，重度肥胖回落至 `+14.0`）。
    pub softness_delta: f32,
    /// 对 `effective_dependency` 的偏置（`-6.0` 升至 `fat=60` 峰值 `+16.0`，重度肥胖回落至 `+10.0`）。
    pub dependency_delta: f32,
    /// 重度肥胖区的疲劳放大倍率（`<= 70` 为 `1.0`，`100` 时升至 `1.35`）。
    pub fatigue_burden_mult: f32,
}

/// 体脂对 `effective_lively` 的平滑 Hermite 曲线。
pub fn fat_lively_curve(body_fat: f32) -> f32 {
    let fat = clamp(body_fat);
    if fat <= 30.0 {
        hermite_seg(fat, 0.0, 30.0, 4.0, 0.0)
    } else if fat <= 35.0 {
        hermite_seg(fat, 30.0, 35.0, 0.0, -4.0)
    } else if fat <= 70.0 {
        hermite_seg(fat, 35.0, 70.0, -4.0, -18.0)
    } else {
        hermite_seg(fat, 70.0, 100.0, -18.0, -34.0)
    }
}

/// 体脂对 `effective_softness` 的三段非线性 Hermite 曲线（`fat = 60` 达峰 `+22.0`）。
pub fn fat_softness_curve(body_fat: f32) -> f32 {
    let fat = clamp(body_fat);
    if fat <= 35.0 {
        hermite_seg(fat, 0.0, 35.0, -12.0, 0.0)
    } else if fat <= 60.0 {
        hermite_seg(fat, 35.0, 60.0, 0.0, 22.0)
    } else {
        hermite_seg(fat, 60.0, 100.0, 22.0, 14.0)
    }
}

/// 体脂对 `effective_dependency` 的三段非线性 Hermite 曲线（`fat = 60` 达峰 `+16.0`）。
pub fn fat_dependency_curve(body_fat: f32) -> f32 {
    let fat = clamp(body_fat);
    if fat <= 35.0 {
        hermite_seg(fat, 0.0, 35.0, -6.0, 0.0)
    } else if fat <= 60.0 {
        hermite_seg(fat, 35.0, 60.0, 0.0, 16.0)
    } else {
        hermite_seg(fat, 60.0, 100.0, 16.0, 10.0)
    }
}

/// 一次性求取体脂三段曲线的全部调制输出。
pub fn fat_curve_effect(body_fat: f32) -> FatCurveEffect {
    let fat = clamp(body_fat);
    let fatigue_burden_mult = if fat <= 70.0 {
        1.0
    } else {
        hermite_seg(fat, 70.0, 100.0, 1.0, 1.35)
    };
    FatCurveEffect {
        zone: BodyFatZone::from_body_fat(fat),
        lively_delta: fat_lively_curve(fat),
        softness_delta: fat_softness_curve(fat),
        dependency_delta: fat_dependency_curve(fat),
        fatigue_burden_mult,
    }
}

fn hermite_seg(x: f32, x0: f32, x1: f32, y0: f32, y1: f32) -> f32 {
    let u = ((x - x0) / (x1 - x0)).clamp(0.0, 1.0);
    let s = u * u * (3.0 - 2.0 * u);
    y0 + (y1 - y0) * s
}
