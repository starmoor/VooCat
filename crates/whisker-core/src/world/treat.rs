//! 小鱼干 / 猫条交互投喂状态机：驱动 3.8s~4.2s 满足咀嚼/舔舐演出、饱腹与情绪提升、`SoundCue::Munch` 节拍音效与安全退场门控。

use crate::{
    event::TreatKind,
    stage_prop::{PropKind, sample_interactive_prop},
};

use super::*;

/// 投喂小鱼干满足咀嚼演出时长（毫秒）。
pub const TREAT_FISH_DURATION_MS: u64 = 3_800;
/// 投喂猫条满足舔舐演出时长（毫秒）。
pub const TREAT_TUBE_DURATION_MS: u64 = 4_200;
/// 投喂演出中二次咀嚼音效节拍间隔（毫秒）。
pub const TREAT_MUNCH_INTERVAL_MS: u64 = 1_150;
/// 投喂满足后的喜悦余韵时长（毫秒，用于驱动 `AmbientMoodKind::HappyHearts`）。
pub const TREAT_AFTERGLOW_MS: u64 = 12_000;

/// 交互投喂只读状态快照（供控制面与测试查询）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TreatStatus {
    pub active: bool,
    pub kind: Option<TreatKind>,
    pub remaining_ms: u64,
    pub elapsed_ms: u64,
    pub fed_count: u32,
}

impl TreatStatus {
    /// 当前投喂零食的稳定字符串标签（`none|fish|tube`）。
    pub const fn kind_label(self) -> &'static str {
        match self.kind {
            None => "none",
            Some(kind) => kind.as_str(),
        }
    }
}

/// `World` 内部持有的交互投喂状态（仅驻留内存，不写入 `Snapshot`）。
#[derive(Debug, Clone)]
pub(super) struct TreatState {
    active: Option<TreatKind>,
    elapsed_ms: u64,
    duration_ms: u64,
    next_munch_ms: u64,
    sound_step: u8,
    fed_count: u32,
    last_satisfied_at: Option<MonoMs>,
}

impl TreatState {
    pub(super) fn new() -> Self {
        Self {
            active: None,
            elapsed_ms: 0,
            duration_ms: 0,
            next_munch_ms: 0,
            sound_step: 0,
            fed_count: 0,
            last_satisfied_at: None,
        }
    }

    pub(super) fn is_active(&self) -> bool {
        self.active.is_some()
    }

    pub(super) fn active_kind(&self) -> Option<TreatKind> {
        self.active
    }

    pub(super) fn elapsed_sec(&self) -> f32 {
        self.elapsed_ms as f32 / 1000.0
    }

    pub(super) fn prop_kind(kind: TreatKind) -> PropKind {
        match kind {
            TreatKind::Fish => PropKind::TreatFish,
            TreatKind::Tube => PropKind::TreatTube,
        }
    }

    pub(super) fn duration_for(kind: TreatKind) -> u64 {
        match kind {
            TreatKind::Fish => TREAT_FISH_DURATION_MS,
            TreatKind::Tube => TREAT_TUBE_DURATION_MS,
        }
    }

    /// 计算最近一次投喂余韵剩余比例（`0.0..=1.0`，超期或未投喂返回 `0.0`）。
    pub(super) fn afterglow_ratio(&self, now: MonoMs) -> f32 {
        if self.active.is_some() {
            return 1.0;
        }
        let Some(at) = self.last_satisfied_at else {
            return 0.0;
        };
        let elapsed = now.0.saturating_sub(at.0);
        if elapsed >= TREAT_AFTERGLOW_MS {
            return 0.0;
        }
        (1.0 - elapsed as f32 / TREAT_AFTERGLOW_MS as f32).clamp(0.0, 1.0)
    }

    pub(super) fn status(&self) -> TreatStatus {
        TreatStatus {
            active: self.active.is_some(),
            kind: self.active,
            remaining_ms: self.duration_ms.saturating_sub(self.elapsed_ms),
            elapsed_ms: self.elapsed_ms,
            fed_count: self.fed_count,
        }
    }
}

impl World {
    /// 当前是否正处于小鱼干 / 猫条交互投喂演出中。
    pub fn treat_active(&self) -> bool {
        self.treat.is_active() && !self.treat_blocked()
    }

    /// 导出只读交互投喂状态快照（供控制面与测试查询）。
    pub fn treat_status(&self) -> TreatStatus {
        if self.treat_blocked() {
            TreatStatus {
                active: false,
                kind: None,
                remaining_ms: 0,
                elapsed_ms: 0,
                fed_count: self.treat.fed_count,
            }
        } else {
            self.treat.status()
        }
    }

    /// 当前是否命中投喂安全退出/拒绝门控（全屏、开箱、退场、睡眠、密码框、捂眼、被拎起或物理飞行/下落）。
    pub(super) fn treat_blocked(&self) -> bool {
        self.perception.has_fullscreen()
            || self.onboard.is_some()
            || self.depart.is_some()
            || self.behavior.current == Behavior::Sleep
            || self.perception.password_focus
            || self.cover.is_active()
            || self.behavior.is_held()
            || self.behavior.is_physical()
    }

    /// 处理 `Event::FeedTreat`：校验安全门控，提升饱腹/开心/亲密情绪，播放 `SoundCue::Munch` 与满足台词信号。
    pub(super) fn handle_feed_treat(&mut self, kind: TreatKind) -> Vec<Effect> {
        let now = self.last_mono.unwrap_or(self.last_tick);
        if self.treat_blocked() {
            self.exit_treat_safely();
            return Vec::new();
        }
        let food_kind = match kind {
            TreatKind::Fish => crate::stats::FoodKind::TreatFish,
            TreatKind::Tube => crate::stats::FoodKind::TreatTube,
        };
        let joy_boost = match kind {
            TreatKind::Fish => 0.30,
            TreatKind::Tube => 0.34,
        };
        let (feed_res, mut effects) = self.apply_bio_feed(food_kind, 10.0, joy_boost);
        if !feed_res.outcome.is_accepted() {
            let _ = self
                .behavior
                .force_micro(crate::behavior::MicroId::EarSwivel, None);
            return effects;
        }

        // 让出其他互斥舞台互动，保证投喂道具干净入场。
        if self.laser_active() {
            self.exit_laser_safely(true);
        }
        if self.peek_box_active() {
            self.exit_peek_box_safely();
        }
        if self.yarn_active() {
            self.exit_yarn_safely();
        }
        self.exit_env_act_safely();
        self.leave_nest_gracefully();
        self.exit_peer_skit_safely();
        let duration = TreatState::duration_for(kind);
        self.treat.active = Some(kind);
        self.treat.elapsed_ms = 0;
        self.treat.duration_ms = duration;
        self.treat.next_munch_ms = match kind {
            TreatKind::Fish => TREAT_MUNCH_INTERVAL_MS,
            TreatKind::Tube => 950,
        };
        self.treat.sound_step = 0;
        self.treat.fed_count = self.treat.fed_count.saturating_add(1);
        self.treat.last_satisfied_at = Some(now);

        self.behavior.note_action(Action::Snack, now);
        self.rig_blender.apply_impulse(0.0, 72.0, 6.0);
        self.current_rig = None;

        let (init_cue, init_gain) = match kind {
            TreatKind::Fish => (SoundCue::Munch, 0.78),
            TreatKind::Tube => (SoundCue::TreatMeow, 0.86),
        };
        if let Some(snd) = self.try_emit_sound(init_cue, init_gain, now) {
            effects.push(snd);
        }
        if self.treat_allows_speech() {
            effects.push(Effect::Speak {
                text: String::new(),
                ms: 3_000,
                reason: Reason::Petted {
                    action: Action::Snack,
                },
            });
        }
        effects.push(Effect::Present);
        effects
    }

    /// 安全中断当前投喂并触发零食道具退场。
    pub(super) fn exit_treat_safely(&mut self) {
        if self.treat.active.is_some() {
            self.treat.active = None;
            self.treat.elapsed_ms = 0;
            self.treat.duration_ms = 0;
            self.treat.next_munch_ms = 0;
            self.treat.sound_step = 0;
            if self
                .stage_prop
                .current()
                .is_some_and(|sp| matches!(sp.kind, PropKind::TreatFish | PropKind::TreatTube))
            {
                self.stage_prop.interrupt();
            }
            self.current_rig = None;
        }
    }

    fn treat_allows_speech(&self) -> bool {
        !self.perception.is_quiet()
            && !self.cover.is_active()
            && !self.perception.password_focus
            && !self.pomodoro.is_quiet_focus()
            && !self.do_not_disturb
    }

    /// 每拍推进投喂咀嚼/舔舐演出计时、节拍咀嚼/喵嗷音效与自然平滑退场。
    pub(super) fn tick_treat(&mut self, now: MonoMs, dt_ms: u64) -> Vec<Effect> {
        let Some(kind) = self.treat.active else {
            return Vec::new();
        };
        if self.treat_blocked() {
            self.exit_treat_safely();
            return Vec::new();
        }
        self.treat.elapsed_ms = self.treat.elapsed_ms.saturating_add(dt_ms);
        if self.treat.elapsed_ms >= self.treat.duration_ms {
            // 正常演出收尾：清零活跃态，交由 `StagePropState::sync(None, dt)` 平滑退场，并记录满足余韵。
            self.treat.active = None;
            self.treat.elapsed_ms = 0;
            self.treat.duration_ms = 0;
            self.treat.next_munch_ms = 0;
            self.treat.sound_step = 0;
            self.treat.last_satisfied_at = Some(now);
            return Vec::new();
        }
        let mut effects = Vec::new();
        if self.treat.elapsed_ms >= self.treat.next_munch_ms {
            self.treat.sound_step = self.treat.sound_step.saturating_add(1);
            let (step_gap, cue, gain) = match kind {
                TreatKind::Fish => (TREAT_MUNCH_INTERVAL_MS, SoundCue::Munch, 0.72),
                TreatKind::Tube => {
                    if self.treat.sound_step % 2 == 1 {
                        (950, SoundCue::Munch, 0.74)
                    } else {
                        (950, SoundCue::TreatMeow, 0.82)
                    }
                }
            };
            self.treat.next_munch_ms = self.treat.next_munch_ms.saturating_add(step_gap);
            if let Some(snd) = self.try_emit_sound(cue, gain, now) {
                effects.push(snd);
            }
        }
        effects
    }

    /// 供 `World::raw_pose` 采样当前投喂姿态（覆盖非物理态普通待机姿态）。
    pub(super) fn sample_active_treat_pose(&self) -> Option<crate::pose::Pose> {
        let kind = self.treat.active_kind()?;
        if self.behavior.is_physical() {
            return None;
        }
        let (mut pose, _) =
            sample_interactive_prop(TreatState::prop_kind(kind), self.treat.elapsed_sec());
        pose.collar = self.collar;
        pose.flip = self.behavior.facing_left;
        Some(pose)
    }

    /// 供 `World::tick` 同步 `StagePropState` 所需的 `PropKind::TreatFish` / `TreatTube` 与连续参数。
    pub(super) fn treat_prop_param(&self) -> Option<(PropKind, f32)> {
        let kind = self.treat.active_kind()?;
        let prop_kind = TreatState::prop_kind(kind);
        let (_, param) = sample_interactive_prop(prop_kind, self.treat.elapsed_sec());
        Some((prop_kind, param))
    }
}
