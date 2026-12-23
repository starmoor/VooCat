//! 胃容积、消化缓冲排空与零食犯腻防刷分门控状态机（L3 内存态，预留按食物 ID 滑窗槽位）。

use std::collections::BTreeMap;

use super::tuning::BioTuning;
use super::{BodyState, FoodId, FoodKind, FoodSpec, TASTE_MAX, TASTE_MIN, TasteProfile, clamp};

/// 每千卡热量对应的总饥饿缓解量（110 kcal 主食总计缓解 45.0 饥饿，35% 即刻 + 65% 消化流出）。
pub const HUNGER_RELIEF_PER_KCAL: f32 = 45.0 / 110.0;
/// 胃内待消化热量安全上限（防手改或异常注入导致无界堆积）。
const MAX_STOMACH_KCAL: f32 = 2000.0;
/// 单次消化步进时间上限（1 年），与 `Stats::advance` 一致。
const MAX_DIGEST_MS: u64 = 366 * 86_400_000;
/// 主食半饱时摄入热量与胃充盈的比例（50%）。
const MEAL_PARTIAL_INTAKE_RATIO: f32 = 0.50;
/// 主食半饱时的情绪收益倍率（0.4×）。
const MEAL_PARTIAL_JOY_SCALE: f32 = 0.40;
/// 排空尾数归零阈值，避免浮点残渣长驻。
const DRAIN_EPSILON: f32 = 1e-6;

/// 投喂门控判定结果（稳定英文枚举，供表现层与 `target = "bio"` 审计日志消费）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FeedOutcome {
    /// 正常欢快进食（含零食馋嘴穿透）。
    Eaten,
    /// 主食半饱减半进食（50% 热量与充盈，0.4× 情绪收益）。
    Partial,
    /// 胃满或不饿拒吃（零热量、零情绪收益）。
    RefusedFull,
    /// 零食犯腻或极满甩头拒吃（零热量、零情绪收益）。
    RefusedSatiated,
}

impl FeedOutcome {
    /// 稳定英文 `snake_case` 协议键名。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Eaten => "eaten",
            Self::Partial => "partial",
            Self::RefusedFull => "refused_full",
            Self::RefusedSatiated => "refused_satiated",
        }
    }

    /// 是否实际吃进食物。
    pub const fn is_accepted(self) -> bool {
        matches!(self, Self::Eaten | Self::Partial)
    }
}

/// 单次投喂结算结果：记录实际吃进的热量、充盈增量、情绪倍率与即时生理变化。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FeedResult {
    pub outcome: FeedOutcome,
    /// 实际进入胃部的待消化热量（kcal）；拒吃时严格为 `0.0`。
    pub kcal_added: f32,
    /// 实际增加的机械胃充盈度；拒吃时严格为 `0.0`。
    pub fullness_added: f32,
    /// 本次增加的零食犯腻度；拒吃或非零食为 `0.0`。
    pub satiation_added: f32,
    /// 情绪收益倍率（`Joy` 与 `Happiness` 增益乘子）；拒吃时严格为 `0.0`。
    pub joy_scale: f32,
    /// 进食瞬间的即刻饥饿缓解量（负值表示减饿，对应总饱腹的 35%）。
    pub immediate_hunger_delta: f32,
    /// 进食带来的口渴变化量（正值微渴，负值补水）。
    pub thirst_delta: f32,
    /// 进食带来的健康微调值。
    pub health_delta: f32,
}

impl FeedResult {
    const fn refused(outcome: FeedOutcome) -> Self {
        Self {
            outcome,
            kcal_added: 0.0,
            fullness_added: 0.0,
            satiation_added: 0.0,
            joy_scale: 0.0,
            immediate_hunger_delta: 0.0,
            thirst_delta: 0.0,
            health_delta: 0.0,
        }
    }
}

/// 单次消化推进的输出：流出的胃充盈、转入 `energy_balance` 的热量与延迟饱腹缓解量。
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct DigestionStep {
    pub drained_fullness: f32,
    pub drained_kcal: f32,
    /// 随胃内热量流出产生的延迟饥饿缓解量（负值表示减饿，对应总饱腹的 65%）。
    pub hunger_delta: f32,
    pub satiation_decayed: f32,
}

/// L3 瞬态消化缓冲与零食犯腻状态（纯内存，不落盘）。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct StomachState {
    /// 机械胃充盈度（`0.0..=1.0`）。
    pub stomach_fullness: f32,
    /// 胃内待消化热量（`>= 0.0` kcal）。
    pub stomach_kcal: f32,
    /// 零食馋嘴/犯腻度（`0.0..=1.0`）。
    pub treat_satiation: f32,
    /// Phase 3 扩展预留：按稳定 `FoodId` 计次的近期进食滑窗槽位。
    pub recent_food_counts: BTreeMap<FoodId, u16>,
}

impl StomachState {
    /// 构建指定初始状态并立即执行合法化清洗。
    pub fn new(stomach_fullness: f32, stomach_kcal: f32, treat_satiation: f32) -> Self {
        let mut state = Self {
            stomach_fullness,
            stomach_kcal,
            treat_satiation,
            recent_food_counts: BTreeMap::new(),
        };
        state.sanitize();
        state
    }

    /// 仿真标准初始基线（`stomach_fullness = 0.25`，与测试基线一致）。
    pub fn baseline() -> Self {
        Self {
            stomach_fullness: 0.25,
            stomach_kcal: 50.0,
            treat_satiation: 0.0,
            recent_food_counts: BTreeMap::new(),
        }
    }

    /// 清洗非法浮点与越界字段，确保所有状态有限且落在闭区间内。
    pub fn sanitize(&mut self) {
        self.stomach_fullness = sanitize_unit(self.stomach_fullness);
        self.stomach_kcal = if self.stomach_kcal.is_finite() {
            self.stomach_kcal.clamp(0.0, MAX_STOMACH_KCAL)
        } else {
            0.0
        };
        self.treat_satiation = sanitize_unit(self.treat_satiation);
        self.recent_food_counts
            .retain(|k, v| !k.trim().is_empty() && *v > 0);
    }

    /// 便捷投喂内建食物种类（自动从 `TasteProfile` 读取先天口味偏置）。
    pub fn feed_kind(
        &mut self,
        kind: FoodKind,
        current_hunger: f32,
        taste: &TasteProfile,
        tuning: &BioTuning,
    ) -> FeedResult {
        self.feed(kind.spec(), current_hunger, taste.factor_for(kind), tuning)
    }

    /// 按 `FoodSpec`、当前饥饿度、先天口味偏置与调参表执行投喂门控判定。
    pub fn feed(
        &mut self,
        spec: FoodSpec,
        current_hunger: f32,
        taste_bias: f32,
        tuning: &BioTuning,
    ) -> FeedResult {
        self.sanitize();
        let t = tuning.sanitized();
        let hunger = clamp(current_hunger);
        let bias = sanitize_taste(taste_bias);
        let spec_kcal = finite_non_neg(spec.kcal);
        let spec_fullness = sanitize_unit(spec.fullness);
        let spec_satiation = sanitize_unit(spec.satiation);
        let spec_thirst = if spec.thirst.is_finite() {
            spec.thirst
        } else {
            0.0
        };

        match spec.kind {
            FoodKind::Meal => {
                if self.stomach_fullness >= t.meal_refuse_fullness || hunger < t.meal_refuse_hunger
                {
                    return FeedResult::refused(FeedOutcome::RefusedFull);
                }
                let is_partial = self.stomach_fullness >= t.meal_partial_fullness;
                let (outcome, intake_ratio, joy_scale, overfull) = if is_partial {
                    (
                        FeedOutcome::Partial,
                        MEAL_PARTIAL_INTAKE_RATIO,
                        MEAL_PARTIAL_JOY_SCALE * bias,
                        true,
                    )
                } else {
                    (FeedOutcome::Eaten, 1.0, bias, false)
                };
                let kcal_added = spec_kcal * intake_ratio;
                let before_full = self.stomach_fullness;
                self.stomach_fullness =
                    (self.stomach_fullness + spec_fullness * intake_ratio).clamp(0.0, 1.0);
                self.stomach_kcal = (self.stomach_kcal + kcal_added).clamp(0.0, MAX_STOMACH_KCAL);
                self.record_recent_food(spec.id);

                FeedResult {
                    outcome,
                    kcal_added,
                    fullness_added: (self.stomach_fullness - before_full).max(0.0),
                    satiation_added: 0.0,
                    joy_scale,
                    immediate_hunger_delta: -(kcal_added
                        * HUNGER_RELIEF_PER_KCAL
                        * t.immediate_hunger_relief_ratio),
                    thirst_delta: spec_thirst * intake_ratio,
                    health_delta: finite_or_zero(spec.health_delta(overfull)),
                }
            }
            FoodKind::Water => {
                if self.stomach_fullness >= t.water_refuse_fullness {
                    return FeedResult::refused(FeedOutcome::RefusedFull);
                }
                let before_full = self.stomach_fullness;
                self.stomach_fullness = (self.stomach_fullness + spec_fullness).clamp(0.0, 1.0);
                self.record_recent_food(spec.id);

                FeedResult {
                    outcome: FeedOutcome::Eaten,
                    kcal_added: 0.0,
                    fullness_added: (self.stomach_fullness - before_full).max(0.0),
                    satiation_added: 0.0,
                    joy_scale: bias,
                    immediate_hunger_delta: 0.0,
                    thirst_delta: spec_thirst,
                    health_delta: finite_or_zero(spec.health_delta(false)),
                }
            }
            FoodKind::TreatFish | FoodKind::TreatTube => {
                if self.stomach_fullness >= t.treat_refuse_fullness
                    || self.treat_satiation >= t.treat_refuse_satiation
                {
                    return FeedResult::refused(FeedOutcome::RefusedSatiated);
                }
                let joy_scale = (1.0 - self.treat_satiation)
                    .clamp(0.0, 1.0)
                    .powf(t.treat_joy_exponent)
                    * bias;
                let before_full = self.stomach_fullness;
                let before_sat = self.treat_satiation;
                self.stomach_fullness = (self.stomach_fullness + spec_fullness).clamp(0.0, 1.0);
                self.stomach_kcal = (self.stomach_kcal + spec_kcal).clamp(0.0, MAX_STOMACH_KCAL);
                self.treat_satiation = (self.treat_satiation + spec_satiation).clamp(0.0, 1.0);
                self.record_recent_food(spec.id);

                FeedResult {
                    outcome: FeedOutcome::Eaten,
                    kcal_added: spec_kcal,
                    fullness_added: (self.stomach_fullness - before_full).max(0.0),
                    satiation_added: (self.treat_satiation - before_sat).max(0.0),
                    joy_scale,
                    immediate_hunger_delta: -(spec_kcal
                        * HUNGER_RELIEF_PER_KCAL
                        * t.immediate_hunger_relief_ratio),
                    thirst_delta: spec_thirst,
                    health_delta: finite_or_zero(spec.health_delta(false)),
                }
            }
        }
    }

    /// 推进自然消化排空与零食犯腻自然回落，返回应写入 `energy_balance` 的热量与延迟饱腹缓解量。
    pub fn digest(&mut self, state: BodyState, dt_ms: u64, tuning: &BioTuning) -> DigestionStep {
        self.sanitize();
        if dt_ms == 0 {
            return DigestionStep::default();
        }
        let t = tuning.sanitized();
        let hours = dt_ms.min(MAX_DIGEST_MS) as f32 / 3_600_000.0;
        let drain_rate = match state {
            BodyState::Awake => t.stomach_drain_awake_per_hour,
            BodyState::Sleeping => t.stomach_drain_sleep_per_hour,
        };

        let mut drained_fullness = 0.0;
        let mut drained_kcal = 0.0;

        if self.stomach_fullness > 0.0 {
            let max_drain = drain_rate * hours;
            drained_fullness = self.stomach_fullness.min(max_drain);
            let frac = (drained_fullness / self.stomach_fullness).clamp(0.0, 1.0);
            drained_kcal = self.stomach_kcal * frac;
            self.stomach_fullness = (self.stomach_fullness - drained_fullness).max(0.0);
            self.stomach_kcal = (self.stomach_kcal - drained_kcal).max(0.0);
            if self.stomach_fullness <= DRAIN_EPSILON {
                drained_fullness += self.stomach_fullness;
                drained_kcal += self.stomach_kcal;
                self.stomach_fullness = 0.0;
                self.stomach_kcal = 0.0;
            }
        } else if self.stomach_kcal > 0.0 {
            drained_kcal = self.stomach_kcal;
            self.stomach_kcal = 0.0;
        }

        let satiation_decayed = self
            .treat_satiation
            .min(t.treat_satiation_decay_per_hour * hours);
        self.treat_satiation = (self.treat_satiation - satiation_decayed).max(0.0);
        if self.treat_satiation <= DRAIN_EPSILON {
            self.treat_satiation = 0.0;
            self.recent_food_counts.clear();
        }

        let delayed_ratio = (1.0 - t.immediate_hunger_relief_ratio).clamp(0.0, 1.0);
        DigestionStep {
            drained_fullness,
            drained_kcal,
            hunger_delta: -(drained_kcal * HUNGER_RELIEF_PER_KCAL * delayed_ratio),
            satiation_decayed,
        }
    }

    /// 供长离线（Tier 2–4）一次性将胃内余粮全部消化并清零犯腻度。
    pub fn flush_all(&mut self, tuning: &BioTuning) -> DigestionStep {
        self.sanitize();
        let t = tuning.sanitized();
        let drained_fullness = self.stomach_fullness;
        let drained_kcal = self.stomach_kcal;
        let satiation_decayed = self.treat_satiation;
        self.stomach_fullness = 0.0;
        self.stomach_kcal = 0.0;
        self.treat_satiation = 0.0;
        self.recent_food_counts.clear();
        let delayed_ratio = (1.0 - t.immediate_hunger_relief_ratio).clamp(0.0, 1.0);
        DigestionStep {
            drained_fullness,
            drained_kcal,
            hunger_delta: -(drained_kcal * HUNGER_RELIEF_PER_KCAL * delayed_ratio),
            satiation_decayed,
        }
    }

    fn record_recent_food(&mut self, food_id: &str) {
        if food_id.trim().is_empty() {
            return;
        }
        let count = self
            .recent_food_counts
            .entry(food_id.to_string())
            .or_insert(0);
        *count = count.saturating_add(1);
    }
}

fn sanitize_unit(v: f32) -> f32 {
    if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

fn sanitize_taste(v: f32) -> f32 {
    if v.is_finite() {
        v.clamp(TASTE_MIN, TASTE_MAX)
    } else {
        1.0
    }
}

fn finite_non_neg(v: f32) -> f32 {
    if v.is_finite() { v.max(0.0) } else { 0.0 }
}

fn finite_or_zero(v: f32) -> f32 {
    if v.is_finite() { v } else { 0.0 }
}
