//! 「性格 × 心情」智能涌现导演（R108）：在日常平稳空闲期以 18–30 分钟长冷却克制地概率涌现毛线球、纸箱、晒太阳、入窝或猫抓板。

use crate::{event::YarnCommand, xorshift64};

use super::*;

/// 两次智能涌现之间的最短冷却时长（18 分钟，毫秒）。
pub const EMERGENCE_COOLDOWN_MIN_MS: u64 = 18 * 60_000;
/// 两次智能涌现之间的最长冷却时长（30 分钟，毫秒）。
pub const EMERGENCE_COOLDOWN_MAX_MS: u64 = 30 * 60_000;
/// 冷却就绪后的抽样评估周期（30 秒，毫秒），避免每帧重复掷骰。
pub const EMERGENCE_EVAL_INTERVAL_MS: u64 = 30_000;
/// 判定刚经历高频敲键所需的滑动窗口按键次数下限。
pub const EMERGENCE_KEY_BURST_THRESHOLD: u32 = 16;
/// 高频敲键统计窗口时长（45 秒，毫秒）。
pub const EMERGENCE_KEY_WINDOW_MS: u64 = 45_000;

/// 智能涌现导演可自主触发的 5 类日常趣味演出。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EmergenceKind {
    /// 高顽皮 × 好奇且精力充沛：自主滚出窗口内有界毛线球。
    YarnBall,
    /// 高顽皮 × 好奇且精力充沛：钻纸箱探头躲猫猫。
    PeekBox,
    /// 困倦/偏慵懒或午后柔和时段：自然晒太阳打盹。
    Sunbath,
    /// 困倦/偏慵懒且已摆猫窝：自然回窝蜷睡。
    CozyNest,
    /// 刚经历高频敲键且偏活泼：挠两下猫抓板解压。
    ScratchBreak,
}

impl EmergenceKind {
    /// 稳定协议字符串标签。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::YarnBall => "yarn_ball",
            Self::PeekBox => "peek_box",
            Self::Sunbath => "sunbath",
            Self::CozyNest => "cozy_nest",
            Self::ScratchBreak => "scratch_break",
        }
    }
}

/// `World` 内部持有的智能涌现导演状态机（仅驻留内存，确定性 `splitmix64` + `xorshift64`）。
#[derive(Debug, Clone)]
pub(super) struct EmergenceState {
    rng: u64,
    cooldown_ms: u64,
    eval_accum_ms: u64,
    recent_keys: u32,
    key_window_ms: u64,
    last_emerged: Option<EmergenceKind>,
    emerged_count: u32,
}

fn splitmix64(mut z: u64) -> u64 {
    z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

impl EmergenceState {
    pub(super) fn new(seed: u64) -> Self {
        let mixed = splitmix64(seed ^ 0xE7A1_53C2_9B4D_1087);
        let mut st = Self {
            rng: if mixed == 0 {
                0x9E37_79B9_7F4A_7C15
            } else {
                mixed
            },
            cooldown_ms: 0,
            eval_accum_ms: 0,
            recent_keys: 0,
            key_window_ms: 0,
            last_emerged: None,
            emerged_count: 0,
        };
        // 启动即带入 18–30 分钟长冷却，避免刚打开就刷屏抢戏。
        st.cooldown_ms = st.sample_cooldown_ms();
        st
    }

    fn next_unit_f32(&mut self) -> f32 {
        let r = xorshift64(&mut self.rng);
        ((r >> 11) as f64 / ((1u64 << 53) as f64)) as f32
    }

    fn sample_cooldown_ms(&mut self) -> u64 {
        let span = EMERGENCE_COOLDOWN_MAX_MS.saturating_sub(EMERGENCE_COOLDOWN_MIN_MS);
        let frac = self.next_unit_f32().clamp(0.0, 1.0);
        EMERGENCE_COOLDOWN_MIN_MS.saturating_add(((span as f32) * frac).round() as u64)
    }
}

impl World {
    /// 最近一次自主涌现的演出类型（供遥测与单测观测）。
    pub fn emergence_last(&self) -> Option<EmergenceKind> {
        self.emergence.last_emerged
    }

    /// 运行期累计自主涌现次数。
    pub fn emergence_count(&self) -> u32 {
        self.emergence.emerged_count
    }

    /// 当前剩余涌现长冷却时长（毫秒）。
    pub fn emergence_cooldown_ms(&self) -> u64 {
        self.emergence.cooldown_ms
    }

    /// 记录一次全局键盘活跃脉冲，用于评估高频敲键后的猫抓板解压涌现。
    pub(super) fn note_emergence_key(&mut self) {
        self.emergence.recent_keys = self.emergence.recent_keys.saturating_add(1);
        self.emergence.key_window_ms = 0;
    }

    /// 智能涌现总门控：严格避开免打扰、专注静默、全屏、密码框、捂眼、睡眠、物理态、原地演出锁与既有独占演出。
    pub(super) fn emergence_blocked(&self) -> bool {
        self.do_not_disturb
            || self.pomodoro.is_quiet_focus()
            || self.perception.has_fullscreen()
            || self.perception.password_focus
            || self.cover.is_active()
            || self.onboard.is_some()
            || self.depart.is_some()
            || self.behavior.current == Behavior::Sleep
            || self.behavior.is_physical()
            || self.has_stationary_activity_lock()
            || self.yarn_active()
            || self.laser_active()
            || self.peer_skit_active()
            || self.engagement_snapshot().hand_play_active
    }

    /// 按当前性格 × 心情、疲劳度、微天气联动、社交过载与键盘活跃度计算 5 类候选演出的相对权重。
    fn emergence_weights(&self) -> [(EmergenceKind, f32); 5] {
        let snap = self.engagement_snapshot();
        let cap = self.capability_view();
        let needs = self.stats.needs();
        let fatigue_norm = (needs.fatigue / 100.0).clamp(0.0, 1.0);
        let energy_factor = (1.0 - fatigue_norm * 0.85).clamp(0.05, 1.0);
        let hungry = needs.hunger >= 65.0;
        let low_mood = snap.mood_score < 0.35;
        // 饿了或情绪偏低时显著压低玩耍涌现概率，让主人通过喂食/互动自然改善状态。
        let play_damp = if hungry && low_mood {
            0.08
        } else if hungry || low_mood {
            0.18
        } else {
            1.0
        };
        let social_play_mult = if cap.overstimulated { 0.25 } else { 1.0 };

        let play_drive = snap.playfulness
            * (0.40 + 0.60 * snap.curious_norm)
            * energy_factor
            * play_damp
            * social_play_mult;
        let yarn_w = if play_drive >= 0.28 {
            play_drive * 0.56
        } else {
            0.0
        };
        let peek_w = if play_drive >= 0.32 {
            play_drive * 0.42
        } else {
            0.0
        };

        let lazy_drive =
            ((1.0 - snap.lively_norm) * 0.55 + cap.sleep_pressure * 0.45).clamp(0.0, 1.0);
        let afternoon = self.local_hour().is_some_and(|h| (13..=17).contains(&h));
        let sunbath_w = if lazy_drive >= 0.46 || afternoon {
            let base = (lazy_drive * 0.50 + if afternoon { 0.24 } else { 0.0 })
                * cap.weather_mod.sunbath_weight_mult;
            if low_mood && hungry {
                base * 0.45
            } else {
                base
            }
        } else {
            0.0
        };
        let nest_w = if self.nest_status().placed && lazy_drive >= 0.50 {
            lazy_drive * 0.62 * cap.weather_mod.cozy_nest_weight_mult
        } else {
            0.0
        };

        let scratch_w = if self.emergence.recent_keys >= EMERGENCE_KEY_BURST_THRESHOLD
            && snap.lively_norm >= 0.42
            && !hungry
            && !low_mood
        {
            snap.lively_norm * 0.78
        } else {
            0.0
        };

        use crate::stats::habits::PlayHabitKind;
        [
            (
                EmergenceKind::YarnBall,
                yarn_w * self.play_habits.weight(PlayHabitKind::YarnBall),
            ),
            (
                EmergenceKind::PeekBox,
                peek_w * self.play_habits.weight(PlayHabitKind::PeekBox),
            ),
            (
                EmergenceKind::Sunbath,
                sunbath_w * self.play_habits.weight(PlayHabitKind::Sunbath),
            ),
            (
                EmergenceKind::CozyNest,
                nest_w * self.play_habits.weight(PlayHabitKind::CozyNest),
            ),
            (
                EmergenceKind::ScratchBreak,
                scratch_w * self.play_habits.weight(PlayHabitKind::ScratchBreak),
            ),
        ]
    }

    /// 每拍推进涌现冷却与键盘滑窗；冷却到期且处于平稳空闲期时克制地概率涌现一次契合状态的演出。
    pub(super) fn tick_emergence(&mut self, now: MonoMs, dt_ms: u64) -> Vec<Effect> {
        if dt_ms == 0 {
            return Vec::new();
        }
        self.emergence.key_window_ms = self.emergence.key_window_ms.saturating_add(dt_ms);
        if self.emergence.key_window_ms > EMERGENCE_KEY_WINDOW_MS {
            self.emergence.recent_keys = 0;
            self.emergence.key_window_ms = 0;
        }
        self.emergence.cooldown_ms = self.emergence.cooldown_ms.saturating_sub(dt_ms);

        if self.emergence_blocked() || self.emergence.cooldown_ms > 0 {
            return Vec::new();
        }
        self.emergence.eval_accum_ms = self.emergence.eval_accum_ms.saturating_add(dt_ms);
        if self.emergence.eval_accum_ms < EMERGENCE_EVAL_INTERVAL_MS {
            return Vec::new();
        }
        self.emergence.eval_accum_ms = 0;

        let weights = self.emergence_weights();
        let total: f32 = weights.iter().map(|(_, w)| *w).sum();
        if !total.is_finite() || total <= 0.01 {
            return Vec::new();
        }

        let trigger_prob = (total * 0.48).clamp(0.0, 0.72);
        if self.emergence.next_unit_f32() >= trigger_prob {
            return Vec::new();
        }

        let mut pick = self.emergence.next_unit_f32() * total;
        let mut chosen = weights[0].0;
        for (kind, w) in weights {
            if w <= 0.0 {
                continue;
            }
            if pick <= w {
                chosen = kind;
                break;
            }
            pick -= w;
        }

        let effects = match chosen {
            EmergenceKind::YarnBall => self.handle_yarn_command(YarnCommand::Spawn),
            EmergenceKind::PeekBox => self.start_peek_box(now),
            EmergenceKind::Sunbath => self.handle_sunbath_start(),
            EmergenceKind::CozyNest => self.handle_nap_in_nest(),
            EmergenceKind::ScratchBreak => self.handle_scratch_break_start(),
        };

        // 无论是否产生额外特效，只要对应演出成功激活即进入 18–30 分钟长冷却。
        let activated = match chosen {
            EmergenceKind::YarnBall => self.yarn_active(),
            EmergenceKind::PeekBox => self.peek_box_active(),
            EmergenceKind::Sunbath => self.sunbath_active(),
            EmergenceKind::CozyNest => self.nest_occupied(),
            EmergenceKind::ScratchBreak => self.scratch_break_active(),
        };
        if activated {
            self.emergence.last_emerged = Some(chosen);
            self.emergence.emerged_count = self.emergence.emerged_count.saturating_add(1);
            self.emergence.cooldown_ms = self.emergence.sample_cooldown_ms();
            self.emergence.recent_keys = 0;
            self.emergence.key_window_ms = 0;
        }
        effects
    }
}
