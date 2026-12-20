//! 「专注里程碑解锁猫咪专属小口头禅与彩蛋动作」纯内核引擎（ID-78）：监听专注、补水、便签、步数与小花盆五档高光首次达标跃迁，会话内每档仅自动庆祝一次，并严守隐私与静默门控。

use crate::affect::AffectChannel;
pub use crate::event::{MilestoneEggTier, MilestoneMicroAction};

use super::*;

/// 专注达人解锁阈值：番茄钟已完成专注轮次。
pub const MILESTONE_EGG_FOCUS_THRESHOLD: u32 = 1;
/// 补水小能手解锁阈值：累计一起喝水打卡次数。
pub const MILESTONE_EGG_HYDRATION_THRESHOLD: u64 = 3;
/// 便签清扫王解锁阈值：累计今日便签全清次数。
pub const MILESTONE_EGG_TODO_THRESHOLD: u64 = 1;
/// 桌面漫步王解锁阈值：今日猫步计步数。
pub const MILESTONE_EGG_PEDOMETER_THRESHOLD: u32 = 120;
/// 绿植小园丁解锁阈值：桌面小花盆累计浇水次数。
pub const MILESTONE_EGG_PLANT_THRESHOLD: u16 = 5;
/// 里程碑彩蛋解锁气泡展示时长（毫秒）。
const MILESTONE_EGG_SPEAK_MS: u64 = 4_600;

fn micro_action_rig_impulse(action: MilestoneMicroAction) -> (f32, f32, f32) {
    match action {
        MilestoneMicroAction::SlowBlink => (0.0, 26.0, 3.0),
        MilestoneMicroAction::TailSwish => (36.0, 42.0, 6.0),
        MilestoneMicroAction::Stretch => (0.0, 68.0, 5.0),
        MilestoneMicroAction::Hop => (0.0, 108.0, 9.0),
        MilestoneMicroAction::EarWiggle => (24.0, 34.0, 5.0),
    }
}

/// 供 `win-ui`、`pet-art` 与控制面读取的只读里程碑彩蛋快照。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MilestoneEggSnapshot {
    pub unlocked_count: u8,
    pub total_tiers: u8,
    pub unlocked_mask: u8,
    pub unlocked: Vec<MilestoneEggTier>,
    pub last_unlocked: Option<MilestoneEggTier>,
    pub last_catchphrase: Option<&'static str>,
    pub last_micro_action: Option<MilestoneMicroAction>,
}

/// `World` 内部持有的会话期里程碑彩蛋状态（每档会话内仅自动解锁庆祝一次）。
#[derive(Debug, Clone, Default)]
pub(super) struct MilestoneEggState {
    unlocked_mask: u8,
    last_unlocked: Option<MilestoneEggTier>,
}

impl MilestoneEggState {
    pub(super) const fn new() -> Self {
        Self {
            unlocked_mask: 0,
            last_unlocked: None,
        }
    }

    fn is_unlocked(&self, tier: MilestoneEggTier) -> bool {
        (self.unlocked_mask & tier.bit()) != 0
    }

    fn mark_unlocked(&mut self, tier: MilestoneEggTier) -> bool {
        let was_unlocked = self.is_unlocked(tier);
        self.unlocked_mask |= tier.bit();
        self.last_unlocked = Some(tier);
        !was_unlocked
    }

    fn snapshot(&self) -> MilestoneEggSnapshot {
        let unlocked: Vec<MilestoneEggTier> = MilestoneEggTier::ALL
            .iter()
            .copied()
            .filter(|t| self.is_unlocked(*t))
            .collect();
        MilestoneEggSnapshot {
            unlocked_count: unlocked.len() as u8,
            total_tiers: MilestoneEggTier::ALL.len() as u8,
            unlocked_mask: self.unlocked_mask,
            unlocked,
            last_unlocked: self.last_unlocked,
            last_catchphrase: self.last_unlocked.map(MilestoneEggTier::catchphrase),
            last_micro_action: self.last_unlocked.map(MilestoneEggTier::micro_action),
        }
    }
}

impl World {
    /// 导出只读专注里程碑彩蛋解锁快照。
    pub fn milestone_egg_snapshot(&self) -> MilestoneEggSnapshot {
        self.milestone_eggs.snapshot()
    }

    /// 隐私与静默总门控：密码框/隐私捂眼、全屏、开箱、退场、睡眠、免打扰或番茄钟安静专注期均静默。
    pub(super) fn milestone_egg_quiet(&self) -> bool {
        self.perception.password_focus
            || self.cover.is_active()
            || self.perception.has_fullscreen()
            || self.onboard.is_some()
            || self.depart.is_some()
            || self.behavior.current == Behavior::Sleep
            || self.do_not_disturb
            || self.pomodoro.is_quiet_focus()
    }

    fn tier_reached(&self, tier: MilestoneEggTier) -> bool {
        match tier {
            MilestoneEggTier::FocusChampion => {
                self.milestone_snapshot().pomodoro_completed >= MILESTONE_EGG_FOCUS_THRESHOLD
            }
            MilestoneEggTier::HydrationHero => {
                self.milestone_snapshot().drink_checkins >= MILESTONE_EGG_HYDRATION_THRESHOLD
            }
            MilestoneEggTier::TodoSweeper => {
                self.milestone_snapshot().todo_clears >= MILESTONE_EGG_TODO_THRESHOLD
            }
            MilestoneEggTier::PedometerWalker => {
                self.pedometer_snapshot().steps_today >= MILESTONE_EGG_PEDOMETER_THRESHOLD
            }
            MilestoneEggTier::GreenThumb => {
                self.plant_snapshot().waterings >= MILESTONE_EGG_PLANT_THRESHOLD
            }
        }
    }

    fn celebrate_milestone_egg(&mut self, tier: MilestoneEggTier, now: MonoMs) -> Vec<Effect> {
        if self.milestone_egg_quiet() {
            return Vec::new();
        }
        self.affect.apply_impulse(AffectChannel::Joy, 0.22);
        let (ix, iy, it) = micro_action_rig_impulse(tier.micro_action());
        self.rig_blender.apply_impulse(ix, iy, it);

        let text = tier.catchphrase().to_string();
        let has_ack_bubble = self
            .behavior
            .bubble
            .as_ref()
            .is_some_and(|b| b.kind == crate::behavior::SpeechKind::AckRequired);
        if !has_ack_bubble {
            self.say_with_kind(
                text.clone(),
                crate::behavior::SpeechKind::Passive,
                now,
                MILESTONE_EGG_SPEAK_MS,
            );
        }
        let mut effects = Vec::with_capacity(3);
        if let Some(snd) = self.try_emit_sound(SoundCue::Chirp, 0.62, now) {
            effects.push(snd);
        }
        effects.push(Effect::Speak {
            text,
            ms: MILESTONE_EGG_SPEAK_MS,
            reason: Reason::Petted {
                action: Action::Play,
            },
        });
        effects.push(Effect::Present);
        effects
    }

    /// 每拍检测 5 档里程碑首次达标跃迁：静默期仅记录解锁状态，非静默期轻庆祝一次。
    pub(super) fn tick_milestone_eggs(&mut self, now: MonoMs) -> Vec<Effect> {
        let mut newly_unlocked = None;
        for tier in MilestoneEggTier::ALL {
            if !self.milestone_eggs.is_unlocked(tier) && self.tier_reached(tier) {
                self.milestone_eggs.mark_unlocked(tier);
                newly_unlocked = Some(tier);
            }
        }
        match newly_unlocked {
            Some(tier) => self.celebrate_milestone_egg(tier, now),
            None => Vec::new(),
        }
    }

    /// 处理 `Event::PreviewMilestoneEgg`：用于离线验证与调试直触指定彩蛋档位。
    pub(super) fn handle_preview_milestone_egg(&mut self, tier: MilestoneEggTier) -> Vec<Effect> {
        let now = self.last_mono.unwrap_or(self.last_tick);
        self.milestone_eggs.mark_unlocked(tier);
        self.celebrate_milestone_egg(tier, now)
    }
}
