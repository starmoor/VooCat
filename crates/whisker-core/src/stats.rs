//! 数值模型：饥饿、口渴、疲劳、肥胖、开心、健康、肌肉量七个变量，按小时速率积分，变量之间互相牵制。
//! 规则是数据不是代码，mod 可以改速率与增删变量。每个实例有自己的基因系数与性格维度，所以各不相同。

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

/// 一条速率规则：某状态下某变量每小时的变化量，再按其他变量偏离中点的程度做线性修正。
/// 修正项以 50 为中性点，变量到 100 时贡献整个系数，到 0 时贡献负的。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RateRule {
    pub state: BodyState,
    pub var: Stat,
    pub per_hour: f32,
    pub modifiers: &'static [(Stat, f32)],
}

const AWAKE: &[RateRule] = &[
    RateRule {
        state: BodyState::Awake,
        var: Stat::Hunger,
        per_hour: 5.0,
        modifiers: &[(Stat::Weight, -1.0)],
    },
    RateRule {
        state: BodyState::Awake,
        var: Stat::Thirst,
        per_hour: 7.0,
        modifiers: &[],
    },
    // 越胖越容易累。
    RateRule {
        state: BodyState::Awake,
        var: Stat::Fatigue,
        per_hour: 6.0,
        modifiers: &[(Stat::Weight, 6.0)],
    },
    // 醒着慢慢消耗，越饿烧得越多。
    RateRule {
        state: BodyState::Awake,
        var: Stat::Weight,
        per_hour: -0.5,
        modifiers: &[(Stat::Hunger, -0.6)],
    },
    // 饿、渴、累、胖都拉低开心，任何一个见底都顶不住。
    RateRule {
        state: BodyState::Awake,
        var: Stat::Happiness,
        per_hour: -1.0,
        modifiers: &[
            (Stat::Hunger, -10.0),
            (Stat::Thirst, -8.0),
            (Stat::Fatigue, -8.0),
            (Stat::Weight, -3.0),
        ],
    },
    // 饮食作息正常时健康稳定，严重饥渴、过劳或过胖会慢慢拖低健康。
    RateRule {
        state: BodyState::Awake,
        var: Stat::Health,
        per_hour: 0.2,
        modifiers: &[
            (Stat::Hunger, -3.5),
            (Stat::Thirst, -3.5),
            (Stat::Fatigue, -2.0),
            (Stat::Weight, -2.5),
            (Stat::Muscle, 0.8),
        ],
    },
    // 不活动时肌肉量缓慢回落，饿着肚子掉得更快。
    RateRule {
        state: BodyState::Awake,
        var: Stat::Muscle,
        per_hour: -0.25,
        modifiers: &[(Stat::Hunger, -0.4), (Stat::Fatigue, -0.2)],
    },
];

const SLEEPING: &[RateRule] = &[
    RateRule {
        state: BodyState::Sleeping,
        var: Stat::Hunger,
        per_hour: 2.5,
        modifiers: &[],
    },
    RateRule {
        state: BodyState::Sleeping,
        var: Stat::Thirst,
        per_hour: 3.5,
        modifiers: &[],
    },
    RateRule {
        state: BodyState::Sleeping,
        var: Stat::Fatigue,
        per_hour: -18.0,
        modifiers: &[],
    },
    RateRule {
        state: BodyState::Sleeping,
        var: Stat::Weight,
        per_hour: -0.1,
        modifiers: &[],
    },
    RateRule {
        state: BodyState::Sleeping,
        var: Stat::Happiness,
        per_hour: 1.5,
        modifiers: &[(Stat::Hunger, -4.0), (Stat::Thirst, -3.0)],
    },
    RateRule {
        state: BodyState::Sleeping,
        var: Stat::Health,
        per_hour: 1.0,
        modifiers: &[
            (Stat::Hunger, -2.0),
            (Stat::Thirst, -2.0),
            (Stat::Weight, -1.0),
        ],
    },
    RateRule {
        state: BodyState::Sleeping,
        var: Stat::Muscle,
        per_hour: 0.1,
        modifiers: &[(Stat::Hunger, -0.3)],
    },
];

/// 积分的最大步长。
const MAX_STEP_MS: u64 = 5 * 60 * 1000;
const ADENOSINE_ASYMPTOTE: f64 = 100.0;
const ADENOSINE_WAKE_RATE_PER_HOUR: f64 = 0.095;
const ADENOSINE_SLEEP_TAU_HOURS: f64 = 3.2;

/// 腺苷（Process S）疲劳积累与睡眠清除的昼夜相位倍率。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AdenosineRates {
    /// 清醒期间腺苷饱和积累倍率（默认 `1.0`，非有限值回退 `1.0`，钳制到 `[0.2, 4.0]`）。
    pub awake_mult: f32,
    /// 睡眠期间腺苷指数清除倍率（默认 `1.0`，非有限值回退 `1.0`，钳制到 `[0.2, 4.0]`）。
    pub sleep_mult: f32,
}

impl AdenosineRates {
    pub const NEUTRAL: Self = Self {
        awake_mult: 1.0,
        sleep_mult: 1.0,
    };

    fn sanitized(self) -> Self {
        let fix = |v: f32| {
            if v.is_finite() {
                v.clamp(0.2, 4.0)
            } else {
                1.0
            }
        };
        Self {
            awake_mult: fix(self.awake_mult),
            sleep_mult: fix(self.sleep_mult),
        }
    }
}

impl Default for AdenosineRates {
    fn default() -> Self {
        Self::NEUTRAL
    }
}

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

/// 一次动作带来的即时变化。喂食、喝水、玩耍都用它。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Delta {
    pub stat: Stat,
    pub amount: f32,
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

mod profile;
pub use profile::{
    BREEDS, Breed, DEFAULT_AGE_MONTHS, MAX_AGE_MONTHS, MIN_AGE_MONTHS, Personality, advance_age,
    age_from_seed, format_age, sanitize_age,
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

    fn set(&mut self, stat: Stat, value: f32) {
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

    /// 套用一次动作。喂食在很饿时增重少，不饿还喂就长胖；玩耍与伸懒腰锻炼肌肉量。
    pub fn apply(&mut self, action: Action) {
        match action {
            Action::Eat => {
                let was_hungry = self.get(Stat::Hunger);
                self.set(Stat::Hunger, was_hungry - 45.0);
                let gain = if was_hungry < 20.0 { 5.0 } else { 1.5 };
                self.set(Stat::Weight, self.get(Stat::Weight) + gain);
                self.set(Stat::Happiness, self.get(Stat::Happiness) + 6.0);
                let health_delta = if was_hungry < 20.0 { -0.5 } else { 1.5 };
                self.set(Stat::Health, self.get(Stat::Health) + health_delta);
            }
            Action::Drink => {
                self.set(Stat::Thirst, self.get(Stat::Thirst) - 55.0);
                self.set(Stat::Happiness, self.get(Stat::Happiness) + 2.0);
                self.set(Stat::Health, self.get(Stat::Health) + 1.0);
            }
            Action::Play => {
                self.set(Stat::Happiness, self.get(Stat::Happiness) + 18.0);
                self.set(Stat::Fatigue, self.get(Stat::Fatigue) + 9.0);
                self.set(Stat::Hunger, self.get(Stat::Hunger) + 6.0);
                self.set(Stat::Thirst, self.get(Stat::Thirst) + 7.0);
                self.set(Stat::Weight, self.get(Stat::Weight) - 1.0);
                self.set(Stat::Muscle, self.get(Stat::Muscle) + 2.5);
                self.set(Stat::Health, self.get(Stat::Health) + 1.2);
            }
            Action::Snack => {
                self.set(Stat::Hunger, self.get(Stat::Hunger) - 12.0);
                self.set(Stat::Weight, self.get(Stat::Weight) + 2.5);
                self.set(Stat::Happiness, self.get(Stat::Happiness) + 10.0);
                self.set(Stat::Health, self.get(Stat::Health) - 0.5);
            }
            Action::Pet => {
                self.set(Stat::Happiness, self.get(Stat::Happiness) + 5.0);
                self.set(Stat::Health, self.get(Stat::Health) + 0.4);
            }
            // 伸懒腰解一点乏，也开心一点、顺手舒展肌肉。
            Action::Stretch => {
                self.set(Stat::Happiness, self.get(Stat::Happiness) + 4.0);
                self.set(Stat::Fatigue, self.get(Stat::Fatigue) - 5.0);
                self.set(Stat::Muscle, self.get(Stat::Muscle) + 0.8);
                self.set(Stat::Health, self.get(Stat::Health) + 0.6);
            }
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

/// 用户或行为层能对宠物做的事。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Eat,
    Drink,
    Play,
    Snack,
    Pet,
    /// 猫自己伸个懒腰，提醒主人起来走走时用。
    Stretch,
}

/// 多套一组通用增量，留给 mod 定义的动作。
impl Stats {
    pub fn apply_deltas(&mut self, deltas: &[Delta]) {
        for d in deltas {
            self.set(d.stat, self.get(d.stat) + d.amount);
        }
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

impl Action {
    /// 右键菜单里显示的名字。
    pub fn label(self) -> &'static str {
        match self {
            Action::Eat => "喂食",
            Action::Drink => "喂水",
            Action::Play => "玩一会儿",
            Action::Snack => "给零食",
            Action::Pet => "摸摸头",
            Action::Stretch => "伸懒腰",
        }
    }

    /// 从菜单下标换回动作。顺序与 `label` 的列举顺序无关，调用方自己维护表。
    pub fn from_label(label: &str) -> Option<Action> {
        [
            Action::Eat,
            Action::Drink,
            Action::Play,
            Action::Snack,
            Action::Pet,
        ]
        .into_iter()
        .find(|a| a.label() == label)
    }
}
