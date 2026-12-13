//! 数值模型：饥饿、口渴、疲劳、肥胖、开心、健康、肌肉量七个变量，按小时速率积分，变量之间互相牵制。
//! 规则是数据不是代码，mod 可以改速率与增删变量。每个实例有自己的基因系数与性格维度，所以各不相同。
//! 子模块导航：速率与腺苷规则 `rules`、品种年龄与性格 `profile`、互动动作与增量 `action`。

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
mod profile;
mod rules;
pub use action::{Action, Delta};
pub use profile::{
    BREEDS, Breed, DEFAULT_AGE_MONTHS, MAX_AGE_MONTHS, MIN_AGE_MONTHS, Personality, advance_age,
    age_from_seed, format_age, sanitize_age,
};
use rules::{
    ADENOSINE_ASYMPTOTE, ADENOSINE_SLEEP_TAU_HOURS, ADENOSINE_WAKE_RATE_PER_HOUR, AWAKE,
    MAX_STEP_MS, SLEEPING,
};
pub use rules::{AdenosineRates, RateRule};

/// 每个实例的基因，缩放对应变量的变化速度。1 是普通。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Genes {
    pub appetite: f32,
    pub hydration: f32,
    pub energy: f32,
    pub metabolism: f32,
    pub cheer: f32,
    pub vitality: f32,
    pub physique: f32,
}

impl Default for Genes {
    fn default() -> Self {
        Genes {
            appetite: 1.0,
            hydration: 1.0,
            energy: 1.0,
            metabolism: 1.0,
            cheer: 1.0,
            vitality: 1.0,
            physique: 1.0,
        }
    }
}

impl Genes {
    fn scale_for(self, stat: Stat) -> f32 {
        match stat {
            Stat::Hunger => self.appetite,
            Stat::Thirst => self.hydration,
            Stat::Fatigue => self.energy,
            Stat::Weight => self.metabolism,
            Stat::Happiness => self.cheer,
            Stat::Health => self.vitality,
            Stat::Muscle => self.physique,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Needs {
    pub hunger: f32,
    pub thirst: f32,
    pub fatigue: f32,
    pub weight: f32,
    pub happiness: f32,
    pub health: f32,
    pub muscle: f32,
}

impl Default for Needs {
    fn default() -> Self {
        Needs {
            hunger: 30.0,
            thirst: 25.0,
            fatigue: 20.0,
            weight: 30.0,
            happiness: 70.0,
            health: 85.0,
            muscle: 35.0,
        }
    }
}

impl Needs {
    /// 由肥胖值与肌肉量换算出的体重，单位千克。默认状态下约 4.5 kg。
    pub fn body_weight_kg(&self) -> f32 {
        let fat = clamp(self.weight);
        let mus = clamp(self.muscle);
        2.6 + fat * 0.042 + mus * 0.018
    }
}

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
mod tests;
