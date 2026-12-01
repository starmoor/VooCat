//! 数值演化速率表（清醒/睡眠规则）与腺苷（Process S）疲劳昼夜相位倍率定义。

use super::{BodyState, Stat};

/// 一条速率规则：某状态下某变量每小时的变化量，再按其他变量偏离中点的程度做线性修正。
/// 修正项以 50 为中性点，变量到 100 时贡献整个系数，到 0 时贡献负的。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RateRule {
    pub state: BodyState,
    pub var: Stat,
    pub per_hour: f32,
    pub modifiers: &'static [(Stat, f32)],
}

pub(super) const AWAKE: &[RateRule] = &[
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

pub(super) const SLEEPING: &[RateRule] = &[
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
pub(super) const MAX_STEP_MS: u64 = 5 * 60 * 1000;
pub(super) const ADENOSINE_ASYMPTOTE: f64 = 100.0;
pub(super) const ADENOSINE_WAKE_RATE_PER_HOUR: f64 = 0.095;
pub(super) const ADENOSINE_SLEEP_TAU_HOURS: f64 = 3.2;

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

    pub(super) fn sanitized(self) -> Self {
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
