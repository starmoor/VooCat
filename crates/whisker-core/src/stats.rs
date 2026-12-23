//! 数值模型：饥饿、口渴、疲劳、肥胖、开心、健康、肌肉量七个变量，按小时速率积分，变量之间互相牵制。
//! 规则是数据不是代码，mod 可以改速率与增删变量。每个实例有自己的基因系数与性格维度，所以各不相同。
//! 子模块导航：基因与数值快照 `types`、速率与腺苷规则 `rules`、品种性别年龄与性格 `profile`、食物营养画像与口味偏置 `food`、互动动作与增量 `action`、双层心情与公开快照 `attributes`、调参常量与预设 `tuning`、胃容积与犯腻门控 `stomach`、代谢与能量结余求解器 `metabolic`、社交电量与微天气联动 `social`、L4 实时能力视图 `capability`、长期信任与依恋边界 `bonding`、习得玩耍偏好 `habits`、主人作息昼夜偏移 `circadian`、生物基线专项单测 `bio_tests`、Phase 1 生理引擎专项单测 `phase1_tests`、Phase 2 专项单测 `phase2_tests`。

/// 七个生理与状态变量。顺序固定，数组按它排。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Stat {
    /// 0 是吃饱，100 是饿坏。
    Hunger,
    Thirst,
    /// 0 是精神，100 是累垮。
    Fatigue,
    /// 30 上下是正常体重，100 是胖得跑不动。
    Weight,
    /// 0 到 100。
    Happiness,
    /// 0 到 100，长期极度饥饿、口渴、过劳或过胖会慢慢拖低健康。
    Health,
    /// 0 到 100，玩耍与伸展提升肌肉量，久不动会缓慢回落。
    Muscle,
}

pub const STATS: [Stat; 7] = [
    Stat::Hunger,
    Stat::Thirst,
    Stat::Fatigue,
    Stat::Weight,
    Stat::Happiness,
    Stat::Health,
    Stat::Muscle,
];

impl Stat {
    pub fn label(self) -> &'static str {
        match self {
            Stat::Hunger => "饥饿",
            Stat::Thirst => "口渴",
            Stat::Fatigue => "疲劳",
            Stat::Weight => "肥胖",
            Stat::Happiness => "开心",
            Stat::Health => "健康",
            Stat::Muscle => "肌肉量",
        }
    }

    fn initial(self) -> f32 {
        match self {
            Stat::Hunger => 30.0,
            Stat::Thirst => 25.0,
            Stat::Fatigue => 20.0,
            Stat::Weight => 30.0,
            Stat::Happiness => 70.0,
            Stat::Health => 85.0,
            Stat::Muscle => 35.0,
        }
    }
}

/// 宠物当时处于的生理状态，决定用哪一组速率。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BodyState {
    Awake,
    Sleeping,
}

mod action;
mod attributes;
pub mod capability;
mod food;
pub mod metabolic;
mod profile;
mod rules;
pub mod social;
pub mod stomach;
pub mod tuning;
mod types;
pub use action::{Action, Delta};
pub use attributes::{BodyCondition, CatAttributesSnapshot, MoodTone};
pub use capability::{CapabilityInput, CapabilityView};
pub use food::{
    FOOD_ID_MEAL, FOOD_ID_TREAT_FISH, FOOD_ID_TREAT_TUBE, FOOD_ID_WATER, FOOD_KINDS, FOOD_SPECS,
    FoodId, FoodKind, FoodSpec, TASTE_MAX, TASTE_MIN, TasteProfile, food_spec_by_id,
};
pub use metabolic::{
    ActivityLevel, BodyFatZone, FatCurveEffect, MetabolicActivityInput, MetabolicSolver,
    MetabolicStepOutcome, MetabolicTracker, age_bmr_factor, bmr_per_hour, fat_curve_effect,
    fat_dependency_curve, fat_lively_curve, fat_softness_curve, lean_factor, steps_burn_kcal,
};
pub use profile::{
    BREEDS, Breed, BreedBias, CatProfile, DEFAULT_AGE_MONTHS, DEFAULT_BOLDNESS, MAX_AGE_MONTHS,
    MIN_AGE_MONTHS, MetabolicState, Personality, SEXES, Sex, advance_age, age_from_seed,
    format_age, sanitize_age,
};
use rules::{
    ADENOSINE_ASYMPTOTE, ADENOSINE_SLEEP_TAU_HOURS, ADENOSINE_WAKE_RATE_PER_HOUR, AWAKE,
    MAX_STEP_MS, SLEEPING,
};
pub use rules::{AdenosineRates, RateRule};
pub use social::{AffectModulation, SocialBattery, SocialTransition, WeatherBioModifiers};
pub use stomach::{DigestionStep, FeedOutcome, FeedResult, HUNGER_RELIEF_PER_KCAL, StomachState};
pub use tuning::{
    BioTuning, DEFAULT_GROWTH_PACE, GENTLE_GROWTH_PACE, GrowthPace, REALISTIC_GROWTH_PACE,
};
pub use types::{
    GENE_METABOLISM_MAX, GENE_METABOLISM_MIN, GENE_OTHER_MAX, GENE_OTHER_MIN, Genes, Needs,
};

/// 一套数值与它的演化规则。
#[derive(Debug, Clone, PartialEq)]
pub struct Stats {
    values: [f32; 7],
    pub genes: Genes,
    awake: &'static [RateRule],
    sleeping: &'static [RateRule],
}

impl Default for Stats {
    fn default() -> Self {
        Stats::new(Genes::default())
    }
}

impl Stats {
    pub fn new(genes: Genes) -> Stats {
        let mut values = [0.0; 7];
        for (i, stat) in STATS.iter().enumerate() {
            values[i] = stat.initial();
        }
        Stats {
            values,
            genes,
            awake: AWAKE,
            sleeping: SLEEPING,
        }
    }

    pub fn get(&self, stat: Stat) -> f32 {
        self.values[Self::index(stat)]
    }

    pub(super) fn set(&mut self, stat: Stat, value: f32) {
        let i = Self::index(stat);
        self.values[i] = clamp(value);
    }

    fn index(stat: Stat) -> usize {
        STATS.iter().position(|s| *s == stat).unwrap_or(0)
    }

    /// 推进 `dt_ms`。`state` 决定用哪组规则。
    ///
    /// 修正项取自各变量的当前值，一步跨太久就不准了，所以内部切成不超过五分钟的小步，
    /// 补算主人离开的那几个小时时结果与逐帧推进一致。
    pub fn advance(&mut self, state: BodyState, dt_ms: u64) {
        // 一次最多补一年。再长的空档补出来也没有意义，还要循环很多次。
        let mut remaining = dt_ms.min(366 * 86_400_000);
        while remaining > 0 {
            let step = remaining.min(MAX_STEP_MS);
            remaining -= step;
            self.step(state, step);
        }
    }

    /// 按人类腺苷（Process S）机制推进 `dt_ms`：其余六项沿用既定速率，疲劳改为清醒饱和指数积累、
    /// 睡眠指数清除（保留合理余量），并由 `rates` 注入昼夜相位倍率。
    pub fn advance_adenosine(&mut self, state: BodyState, dt_ms: u64, rates: AdenosineRates) {
        let rates = rates.sanitized();
        let energy = if self.genes.energy.is_finite() {
            f64::from(self.genes.energy.max(0.0))
        } else {
            1.0
        };
        let mut remaining = dt_ms.min(366 * 86_400_000);
        while remaining > 0 {
            let step = remaining.min(MAX_STEP_MS);
            remaining -= step;
            let before_fatigue = f64::from(self.get(Stat::Fatigue));
            let before_weight = f64::from(self.get(Stat::Weight));
            self.step(state, step);
            let hours = step as f64 / 3_600_000.0;
            let next_fatigue = match state {
                BodyState::Awake => {
                    let weight_mult = (1.0 + 0.5 * (before_weight - 50.0) / 50.0).clamp(0.5, 2.0);
                    let r = ADENOSINE_WAKE_RATE_PER_HOUR
                        * weight_mult
                        * energy
                        * f64::from(rates.awake_mult);
                    ADENOSINE_ASYMPTOTE
                        - (ADENOSINE_ASYMPTOTE - before_fatigue).max(0.0) * (-r * hours).exp()
                }
                BodyState::Sleeping => {
                    let r = (energy * f64::from(rates.sleep_mult)) / ADENOSINE_SLEEP_TAU_HOURS;
                    before_fatigue * (-r * hours).exp()
                }
            };
            self.set(Stat::Fatigue, next_fatigue as f32);
        }
    }

    fn step(&mut self, state: BodyState, dt_ms: u64) {
        let rules = match state {
            BodyState::Awake => self.awake,
            BodyState::Sleeping => self.sleeping,
        };
        let hours = dt_ms as f32 / 3_600_000.0;
        let before = self.values;
        for rule in rules {
            let mut rate = rule.per_hour;
            for (other, k) in rule.modifiers {
                let deviation = (before[Self::index(*other)] - 50.0) / 50.0;
                rate += k * deviation;
            }
            rate *= self.genes.scale_for(rule.var);
            let i = Self::index(rule.var);
            self.values[i] = clamp(before[i] + rate * hours);
        }
    }

    /// 直接把全部数值设成给定的样子，载入存档用。越界的会被收进范围。
    pub fn restore_needs(&mut self, needs: Needs) {
        for (stat, value) in [
            (Stat::Hunger, needs.hunger),
            (Stat::Thirst, needs.thirst),
            (Stat::Fatigue, needs.fatigue),
            (Stat::Weight, needs.weight),
            (Stat::Happiness, needs.happiness),
            (Stat::Health, needs.health),
            (Stat::Muscle, needs.muscle),
        ] {
            self.set(stat, value);
        }
    }

    pub fn needs(&self) -> Needs {
        Needs {
            hunger: self.get(Stat::Hunger),
            thirst: self.get(Stat::Thirst),
            fatigue: self.get(Stat::Fatigue),
            weight: self.get(Stat::Weight),
            happiness: self.get(Stat::Happiness),
            health: self.get(Stat::Health),
            muscle: self.get(Stat::Muscle),
        }
    }

    /// 情绪值，-1 到 1。负的蔫，正的欢。
    pub fn mood(&self) -> f32 {
        let n = self.needs();
        let discomfort = (n.hunger.max(n.thirst) - 50.0).max(0.0) / 50.0 * 0.6
            + (n.fatigue - 50.0).max(0.0) / 50.0 * 0.4
            + (n.weight - 70.0).max(0.0) / 30.0 * 0.2
            + (50.0 - n.health).max(0.0) / 50.0 * 0.3;
        (n.happiness / 50.0 - 1.0 - discomfort).clamp(-1.0, 1.0)
    }

    /// 最迫切的一件事，按数值从高到低排。超过 70 的才算迫切。
    pub fn urge(&self) -> Option<Stat> {
        [
            (Stat::Hunger, self.get(Stat::Hunger)),
            (Stat::Thirst, self.get(Stat::Thirst)),
            (Stat::Fatigue, self.get(Stat::Fatigue)),
        ]
        .into_iter()
        .filter(|(_, v)| *v >= 70.0)
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(s, _)| s)
    }
}

pub(super) fn clamp(v: f32) -> f32 {
    if v.is_nan() {
        50.0
    } else {
        v.clamp(0.0, 100.0)
    }
}

#[cfg(test)]
mod bio_tests;
#[cfg(test)]
mod phase1_tests;
#[cfg(test)]
mod tests;

pub mod bonding;
pub mod circadian;
pub mod habits;

#[cfg(test)]
mod phase2_tests;
