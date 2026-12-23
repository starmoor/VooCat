//! 习得玩耍偏好模型（Phase 2 Track 5）：维护 5 类日常玩法的有界 EMA 亲和度与均值回归，使同种子猫在长期互动中分化个体癖好。

/// 玩耍亲和度初始值。
pub const PLAY_HABIT_INITIAL: f32 = 1.00;
/// 玩耍亲和度严格下限（防冷门玩法归零）。
pub const PLAY_HABIT_MIN: f32 = 0.60;
/// 玩耍亲和度严格上限（防过拟合，最爱玩法封顶 1.8 倍）。
pub const PLAY_HABIT_MAX: f32 = 1.80;
/// 主人主动陪玩或积极响应某类玩法时的单次强化增量。
pub const PLAY_HABIT_REINFORCE_STEP: f32 = 0.06;
/// 其余四类玩法同步向基准 `1.00` 靠拢的均值回归系数。
pub const PLAY_HABIT_MEAN_REVERT_RATE: f32 = 0.015;

/// 与智能涌现导演 5 类日常演出一一对应的玩法偏好键。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PlayHabitKind {
    YarnBall,
    PeekBox,
    Sunbath,
    CozyNest,
    ScratchBreak,
}

/// 全部 5 类玩法偏好的固定顺序列表。
pub const PLAY_HABIT_KINDS: [PlayHabitKind; 5] = [
    PlayHabitKind::YarnBall,
    PlayHabitKind::PeekBox,
    PlayHabitKind::Sunbath,
    PlayHabitKind::CozyNest,
    PlayHabitKind::ScratchBreak,
];

impl PlayHabitKind {
    /// 稳定英文 `snake_case` 键名，与 `EmergenceKind::as_str` 保持一致。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::YarnBall => "yarn_ball",
            Self::PeekBox => "peek_box",
            Self::Sunbath => "sunbath",
            Self::CozyNest => "cozy_nest",
            Self::ScratchBreak => "scratch_break",
        }
    }

    /// 按稳定英文键名解析玩法类别（忽略大小写与首尾空白）。
    pub fn parse(raw: &str) -> Option<Self> {
        let lower = raw.trim().to_ascii_lowercase();
        PLAY_HABIT_KINDS
            .into_iter()
            .find(|kind| kind.as_str() == lower)
    }

    /// 对应固定数组下标。
    pub const fn index(self) -> usize {
        match self {
            Self::YarnBall => 0,
            Self::PeekBox => 1,
            Self::Sunbath => 2,
            Self::CozyNest => 3,
            Self::ScratchBreak => 4,
        }
    }
}

/// 单次玩耍偏好更新的遥测快照，用于 `target = "bio"` 审计日志。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HabitUpdate {
    pub kind: PlayHabitKind,
    pub before: f32,
    pub after: f32,
    pub delta: f32,
}

impl HabitUpdate {
    /// 格式化为 Phase 2 §6.3 约定的 `target = "bio"` 紧凑键值日志行。
    pub fn format_bio_log(&self) -> String {
        format!(
            "event=habit_update reason=engagement habit={} weight={:.2}->{:.2}({:+.2})",
            self.kind.as_str(),
            self.before,
            self.after,
            self.delta
        )
    }
}

/// 5 类日常玩法的习得亲和度倍率，所有分量恒定落在 `[0.60, 1.80]`。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlayHabits {
    pub yarn_ball: f32,
    pub peek_box: f32,
    pub sunbath: f32,
    pub cozy_nest: f32,
    pub scratch_break: f32,
}

impl Default for PlayHabits {
    fn default() -> Self {
        Self::new()
    }
}

impl PlayHabits {
    /// 创建全分量初始化为 `1.00` 的默认偏好表。
    pub const fn new() -> Self {
        Self {
            yarn_ball: PLAY_HABIT_INITIAL,
            peek_box: PLAY_HABIT_INITIAL,
            sunbath: PLAY_HABIT_INITIAL,
            cozy_nest: PLAY_HABIT_INITIAL,
            scratch_break: PLAY_HABIT_INITIAL,
        }
    }

    /// 清洗非法浮点并严格钳制到 `[0.60, 1.80]`。
    pub fn sanitize(&mut self) {
        self.yarn_ball = clamp_habit(self.yarn_ball);
        self.peek_box = clamp_habit(self.peek_box);
        self.sunbath = clamp_habit(self.sunbath);
        self.cozy_nest = clamp_habit(self.cozy_nest);
        self.scratch_break = clamp_habit(self.scratch_break);
    }

    /// 返回清洗后的副本。
    pub fn sanitized(mut self) -> Self {
        self.sanitize();
        self
    }

    /// 读取指定玩法的亲和度倍率（保底清洗到 `[0.60, 1.80]`）。
    pub fn weight(&self, kind: PlayHabitKind) -> f32 {
        clamp_habit(match kind {
            PlayHabitKind::YarnBall => self.yarn_ball,
            PlayHabitKind::PeekBox => self.peek_box,
            PlayHabitKind::Sunbath => self.sunbath,
            PlayHabitKind::CozyNest => self.cozy_nest,
            PlayHabitKind::ScratchBreak => self.scratch_break,
        })
    }

    /// 按固定顺序返回全部 5 类玩法的清洗后亲和度数组。
    pub fn weights(&self) -> [f32; 5] {
        [
            clamp_habit(self.yarn_ball),
            clamp_habit(self.peek_box),
            clamp_habit(self.sunbath),
            clamp_habit(self.cozy_nest),
            clamp_habit(self.scratch_break),
        ]
    }

    /// 直接设置单项玩法亲和度（经 `[0.60, 1.80]` 清洗）。
    pub fn set(&mut self, kind: PlayHabitKind, value: f32) {
        *self.slot_mut(kind) = clamp_habit(value);
    }

    /// 记录一次主人主动陪玩或积极响应：
    /// 目标项 `+0.06`（封顶 `1.80`），其余四项同步按 `0.015` 向基准 `1.00` 均值回归。
    pub fn record_engagement(&mut self, kind: PlayHabitKind) -> HabitUpdate {
        self.sanitize();
        let before = self.weight(kind);
        for other in PLAY_HABIT_KINDS {
            let slot = self.slot_mut(other);
            if other == kind {
                *slot = (*slot + PLAY_HABIT_REINFORCE_STEP).clamp(PLAY_HABIT_MIN, PLAY_HABIT_MAX);
            } else {
                *slot = (*slot + (PLAY_HABIT_INITIAL - *slot) * PLAY_HABIT_MEAN_REVERT_RATE)
                    .clamp(PLAY_HABIT_MIN, PLAY_HABIT_MAX);
            }
        }
        let after = self.weight(kind);
        HabitUpdate {
            kind,
            before,
            after,
            delta: after - before,
        }
    }

    /// 返回明显高于基准（`> 1.05`）的最偏爱玩法；全部接近基准时返回 `None`。
    pub fn favorite(&self) -> Option<(PlayHabitKind, f32)> {
        let mut best: Option<(PlayHabitKind, f32)> = None;
        for kind in PLAY_HABIT_KINDS {
            let w = self.weight(kind);
            if w > PLAY_HABIT_INITIAL + 0.05 && best.is_none_or(|(_, bw)| w > bw) {
                best = Some((kind, w));
            }
        }
        best
    }

    fn slot_mut(&mut self, kind: PlayHabitKind) -> &mut f32 {
        match kind {
            PlayHabitKind::YarnBall => &mut self.yarn_ball,
            PlayHabitKind::PeekBox => &mut self.peek_box,
            PlayHabitKind::Sunbath => &mut self.sunbath,
            PlayHabitKind::CozyNest => &mut self.cozy_nest,
            PlayHabitKind::ScratchBreak => &mut self.scratch_break,
        }
    }
}

fn clamp_habit(value: f32) -> f32 {
    if value.is_finite() {
        value.clamp(PLAY_HABIT_MIN, PLAY_HABIT_MAX)
    } else {
        PLAY_HABIT_INITIAL
    }
}
