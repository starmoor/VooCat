//! 数值模型：饥饿、口渴、疲劳、肥胖、开心五个变量，按小时速率积分，变量之间互相牵制。
//! 规则是数据不是代码，mod 可以改速率与增删变量。每个实例有自己的基因系数，所以各不相同。

/// 五个变量。顺序固定，数组按它排。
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
}

pub const STATS: [Stat; 5] = [
    Stat::Hunger,
    Stat::Thirst,
    Stat::Fatigue,
    Stat::Weight,
    Stat::Happiness,
];

impl Stat {
    pub fn label(self) -> &'static str {
        match self {
            Stat::Hunger => "饥饿",
            Stat::Thirst => "口渴",
            Stat::Fatigue => "疲劳",
            Stat::Weight => "肥胖",
            Stat::Happiness => "开心",
        }
    }

    fn initial(self) -> f32 {
        match self {
            Stat::Hunger => 30.0,
            Stat::Thirst => 25.0,
            Stat::Fatigue => 20.0,
            Stat::Weight => 30.0,
            Stat::Happiness => 70.0,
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
];

/// 积分的最大步长。
const MAX_STEP_MS: u64 = 5 * 60 * 1000;

/// 每个实例的基因，缩放对应变量的变化速度。1 是普通。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Genes {
    pub appetite: f32,
    pub hydration: f32,
    pub energy: f32,
    pub metabolism: f32,
    pub cheer: f32,
}

impl Default for Genes {
    fn default() -> Self {
        Genes {
            appetite: 1.0,
            hydration: 1.0,
            energy: 1.0,
            metabolism: 1.0,
            cheer: 1.0,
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
        }
    }
}

/// 一次动作带来的即时变化。喂食、喝水、玩耍都用它。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Delta {
    pub stat: Stat,
    pub amount: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Needs {
    pub hunger: f32,
    pub thirst: f32,
    pub fatigue: f32,
    pub weight: f32,
    pub happiness: f32,
}

/// 一套数值与它的演化规则。
#[derive(Debug, Clone, PartialEq)]
pub struct Stats {
    values: [f32; 5],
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
        let mut values = [0.0; 5];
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
        let mut remaining = dt_ms;
        while remaining > 0 {
            let step = remaining.min(MAX_STEP_MS);
            remaining -= step;
            self.step(state, step);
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

    /// 套用一次动作。喂食在很饿时增重少，不饿还喂就长胖。
    pub fn apply(&mut self, action: Action) {
        match action {
            Action::Eat => {
                let was_hungry = self.get(Stat::Hunger);
                self.set(Stat::Hunger, was_hungry - 45.0);
                let gain = if was_hungry < 20.0 { 5.0 } else { 1.5 };
                self.set(Stat::Weight, self.get(Stat::Weight) + gain);
                self.set(Stat::Happiness, self.get(Stat::Happiness) + 6.0);
            }
            Action::Drink => {
                self.set(Stat::Thirst, self.get(Stat::Thirst) - 55.0);
                self.set(Stat::Happiness, self.get(Stat::Happiness) + 2.0);
            }
            Action::Play => {
                self.set(Stat::Happiness, self.get(Stat::Happiness) + 18.0);
                self.set(Stat::Fatigue, self.get(Stat::Fatigue) + 9.0);
                self.set(Stat::Hunger, self.get(Stat::Hunger) + 6.0);
                self.set(Stat::Thirst, self.get(Stat::Thirst) + 7.0);
                self.set(Stat::Weight, self.get(Stat::Weight) - 1.0);
            }
            Action::Snack => {
                self.set(Stat::Hunger, self.get(Stat::Hunger) - 12.0);
                self.set(Stat::Weight, self.get(Stat::Weight) + 2.5);
                self.set(Stat::Happiness, self.get(Stat::Happiness) + 10.0);
            }
            Action::Pet => {
                self.set(Stat::Happiness, self.get(Stat::Happiness) + 5.0);
            }
        }
    }

    pub fn needs(&self) -> Needs {
        Needs {
            hunger: self.get(Stat::Hunger),
            thirst: self.get(Stat::Thirst),
            fatigue: self.get(Stat::Fatigue),
            weight: self.get(Stat::Weight),
            happiness: self.get(Stat::Happiness),
        }
    }

    /// 情绪值，-1 到 1。负的蔫，正的欢。
    pub fn mood(&self) -> f32 {
        let n = self.needs();
        let discomfort = (n.hunger.max(n.thirst) - 50.0).max(0.0) / 50.0 * 0.6
            + (n.fatigue - 50.0).max(0.0) / 50.0 * 0.4
            + (n.weight - 70.0).max(0.0) / 30.0 * 0.2;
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
}

/// 多套一组通用增量，留给 mod 定义的动作。
impl Stats {
    pub fn apply_deltas(&mut self, deltas: &[Delta]) {
        for d in deltas {
            self.set(d.stat, self.get(d.stat) + d.amount);
        }
    }
}

fn clamp(v: f32) -> f32 {
    if v.is_nan() {
        50.0
    } else {
        v.clamp(0.0, 100.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOUR: u64 = 3_600_000;

    #[test]
    fn waking_hours_make_hungry_thirsty_tired() {
        let mut s = Stats::default();
        let before = s.needs();
        s.advance(BodyState::Awake, HOUR);
        let after = s.needs();
        assert!(after.hunger > before.hunger);
        assert!(after.thirst > before.thirst);
        assert!(after.fatigue > before.fatigue);
        assert!(after.weight < before.weight);
    }

    #[test]
    fn sleeping_restores_and_burns_less() {
        let mut s = Stats::default();
        s.apply(Action::Play);
        s.apply(Action::Play);
        let tired = s.get(Stat::Fatigue);
        let hungry_before = s.get(Stat::Hunger);
        s.advance(BodyState::Sleeping, 4 * HOUR);
        assert_eq!(s.get(Stat::Fatigue), 0.0, "睡四小时应当解完乏");
        assert!(tired > 30.0);
        // 睡觉时每小时只饿 2.5，醒着是 5。
        assert!((s.get(Stat::Hunger) - hungry_before - 10.0).abs() < 0.5);
    }

    #[test]
    fn overfeeding_makes_fat() {
        let mut s = Stats::default();
        let w0 = s.get(Stat::Weight);
        // 不饿还连喂三次。
        s.apply(Action::Eat);
        s.apply(Action::Eat);
        s.apply(Action::Eat);
        let w1 = s.get(Stat::Weight);
        assert!(w1 - w0 > 4.0, "不饿时喂食应当明显增重 {w0} -> {w1}");
        // 饿的时候喂，增重少。
        let mut t = Stats::default();
        t.advance(BodyState::Awake, 12 * HOUR);
        assert!(t.get(Stat::Hunger) > 70.0);
        let tw0 = t.get(Stat::Weight);
        t.apply(Action::Eat);
        assert!(t.get(Stat::Weight) - tw0 < 6.0);
    }

    #[test]
    fn happiness_suffers_when_needs_are_high() {
        let mut s = Stats::default();
        s.advance(BodyState::Awake, 12 * HOUR);
        assert!(s.needs().happiness < 60.0, "{:?}", s.needs());
        assert!(s.mood() < 0.2);
    }

    #[test]
    fn values_stay_in_range() {
        let mut s = Stats::default();
        s.advance(BodyState::Awake, 100 * HOUR);
        for stat in STATS {
            let v = s.get(stat);
            assert!((0.0..=100.0).contains(&v), "{stat:?} = {v}");
        }
        assert!(s.urge().is_some(), "三样都满时应当给出最迫切的一件");
    }

    #[test]
    fn urge_picks_the_worst() {
        let mut s = Stats::default();
        s.apply_deltas(&[
            Delta {
                stat: Stat::Thirst,
                amount: 80.0,
            },
            Delta {
                stat: Stat::Hunger,
                amount: 50.0,
            },
        ]);
        assert_eq!(s.urge(), Some(Stat::Thirst));
    }

    #[test]
    fn genes_change_pace() {
        let mut plain = Stats::default();
        let mut glutton = Stats::new(Genes {
            appetite: 2.0,
            ..Genes::default()
        });
        plain.advance(BodyState::Awake, HOUR);
        glutton.advance(BodyState::Awake, HOUR);
        assert!(glutton.get(Stat::Hunger) > plain.get(Stat::Hunger) + 3.0);
    }
}
