//! 「钻纸箱躲猫猫」三段互动状态机（躲藏探头 `Hide`、鼠标靠近探爪 `Swat`、点击或超时惊喜蹦出 `Pop`）、自主低频触发与安全退出门控。

use crate::{
    affect::AffectChannel,
    event::PeekBoxCommand,
    stage_prop::{PeekBoxStage, PropKind, encode_peek_box_param, sample_peek_box},
};

use super::*;

/// 箱内躲藏最短停留时长（毫秒）。
pub const PEEK_BOX_HIDE_MIN_MS: u64 = 12_000;
/// 箱内躲藏最长停留时长（毫秒）。
pub const PEEK_BOX_HIDE_MAX_MS: u64 = 18_000;
/// 探爪拍人阶段时长（毫秒，与 `sample_peek_box` 的 0.9s 节拍一致）。
pub const PEEK_BOX_SWAT_MS: u64 = 900;
/// 惊喜蹦出阶段时长（毫秒，与 `sample_peek_box` 的 1.0s 节拍一致）。
pub const PEEK_BOX_POP_MS: u64 = 1_000;
/// 两次鼠标靠近探爪之间的冷却时长（毫秒），防止箱口鬼畜连拍。
pub const PEEK_BOX_SWAT_COOLDOWN_MS: u64 = 1_800;
/// 触发箱口探爪的鼠标近距感应半径（逻辑像素）。
pub const PEEK_BOX_SWAT_RANGE_PX: f32 = 120.0;
/// 地面闲置达到该时长后允许自主钻纸箱（毫秒）。
pub const PEEK_BOX_AUTO_IDLE_MIN_MS: u64 = 90_000;
/// 两次自主钻纸箱之间的冷却时长（毫秒）。
pub const PEEK_BOX_AUTO_COOLDOWN_MS: u64 = 300_000;
/// 自主钻纸箱允许的最高疲劳值。
const PEEK_BOX_AUTO_MAX_FATIGUE: f32 = 70.0;

/// 「钻纸箱躲猫猫」只读状态快照（供控制面与测试查询）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PeekBoxStatus {
    pub active: bool,
    pub stage: Option<PeekBoxStage>,
    pub swat_count: u8,
    pub remaining_ms: u64,
    pub elapsed_ms: u64,
}

impl PeekBoxStatus {
    /// 当前阶段稳定字符串标签（`inactive|hide|swat|pop`）。
    pub const fn stage_label(self) -> &'static str {
        match self.stage {
            None => "inactive",
            Some(PeekBoxStage::Hide) => "hide",
            Some(PeekBoxStage::Swat) => "swat",
            Some(PeekBoxStage::Pop) => "pop",
        }
    }
}

/// `World` 内部持有的「钻纸箱躲猫猫」状态（仅驻留内存，不写入 `Snapshot`）。
#[derive(Debug, Clone)]
pub(super) struct PeekBoxState {
    active: bool,
    stage: PeekBoxStage,
    stage_ms: u64,
    total_hide_ms: u64,
    hide_budget_ms: u64,
    swat_count: u8,
    swat_cooldown_ms: u64,
    idle_ground_ms: u64,
    auto_cooldown_ms: u64,
    session_seq: u64,
}

impl PeekBoxState {
    pub(super) fn new() -> Self {
        Self {
            active: false,
            stage: PeekBoxStage::Hide,
            stage_ms: 0,
            total_hide_ms: 0,
            hide_budget_ms: PEEK_BOX_HIDE_MIN_MS,
            swat_count: 0,
            swat_cooldown_ms: 0,
            idle_ground_ms: 0,
            auto_cooldown_ms: 0,
            session_seq: 0,
        }
    }

    pub(super) fn is_active(&self) -> bool {
        self.active
    }

    pub(super) fn stage(&self) -> PeekBoxStage {
        self.stage
    }

    pub(super) fn stage_t_sec(&self) -> f32 {
        self.stage_ms as f32 / 1000.0
    }

    /// 计算当前阶段编码后的 `PropPhase::Active(param)` 参数。
    pub(super) fn encoded_param(&self) -> Option<f32> {
        if !self.active {
            return None;
        }
        let progress = match self.stage {
            PeekBoxStage::Hide => ((self.stage_ms as f32 / 1400.0) % 1.0).clamp(0.0, 1.0),
            PeekBoxStage::Swat => (self.stage_ms as f32 / PEEK_BOX_SWAT_MS as f32).clamp(0.0, 1.0),
            PeekBoxStage::Pop => (self.stage_ms as f32 / PEEK_BOX_POP_MS as f32).clamp(0.0, 1.0),
        };
        Some(encode_peek_box_param(self.stage, progress))
    }

    fn remaining_ms(&self) -> u64 {
        if !self.active {
            return 0;
        }
        match self.stage {
            PeekBoxStage::Hide | PeekBoxStage::Swat => {
                self.hide_budget_ms.saturating_sub(self.total_hide_ms)
            }
            PeekBoxStage::Pop => PEEK_BOX_POP_MS.saturating_sub(self.stage_ms),
        }
    }

    fn status(&self) -> PeekBoxStatus {
        PeekBoxStatus {
            active: self.active,
            stage: self.active.then_some(self.stage),
            swat_count: self.swat_count,
            remaining_ms: self.remaining_ms(),
            elapsed_ms: self.total_hide_ms,
        }
    }

    fn roll_hide_budget(&mut self, seed: u64) -> u64 {
        self.session_seq = self.session_seq.wrapping_add(1);
        let mut x = seed ^ self.session_seq.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let r = crate::xorshift64(&mut x);
        let span = PEEK_BOX_HIDE_MAX_MS.saturating_sub(PEEK_BOX_HIDE_MIN_MS) + 1;
        PEEK_BOX_HIDE_MIN_MS + (r % span)
    }
}

impl World {
    /// 当前是否正处于「钻纸箱躲猫猫」互动中。
    pub fn peek_box_active(&self) -> bool {
        self.peek_box.is_active() && !self.peek_box_blocked()
    }

    /// 导出只读「钻纸箱躲猫猫」状态快照（供控制面与渲染/测试查询）。
    pub fn peek_box_status(&self) -> PeekBoxStatus {
        if self.peek_box_blocked() {
            PeekBoxStatus {
                active: false,
                stage: None,
                swat_count: self.peek_box.swat_count,
                remaining_ms: 0,
                elapsed_ms: 0,
            }
        } else {
            self.peek_box.status()
        }
    }

    /// 当前是否命中「钻纸箱躲猫猫」安全退出门控。
    pub(super) fn peek_box_blocked(&self) -> bool {
        self.perception.has_fullscreen()
            || self.perception.password_focus
            || self.cover.is_active()
            || self.onboard.is_some()
            || self.depart.is_some()
            || self.behavior.is_held()
            || self.behavior.is_physical()
            || self.do_not_disturb
            || self.laser_active()
    }

    /// 处理 `Event::PeekBox` 控制命令。
    pub(super) fn handle_peek_box_command(&mut self, cmd: PeekBoxCommand) -> Vec<Effect> {
        let now = self.last_mono.unwrap_or(self.last_tick);
        match cmd {
            PeekBoxCommand::Start => self.start_peek_box(now),
            PeekBoxCommand::Swat => self.trigger_peek_box_swat(now),
            PeekBoxCommand::Pop => self.trigger_peek_box_pop(now),
            PeekBoxCommand::Stop => {
                self.exit_peek_box_safely();
                vec![Effect::Present]
            }
        }
    }

    /// 进入纸箱躲猫猫 `Hide` 阶段；命中安全门控时拒绝进入。
    pub(super) fn start_peek_box(&mut self, now: MonoMs) -> Vec<Effect> {
        if self.peek_box_blocked() {
            self.exit_peek_box_safely();
            return Vec::new();
        }
        if self.peek_box.active {
            return vec![Effect::Present];
        }
        self.exit_treat_safely();
        self.exit_yarn_safely();
        self.exit_env_act_safely();
        self.leave_nest_gracefully();
        self.exit_peer_skit_safely();
        self.exit_breathing_safely();
        let budget = self.peek_box.roll_hide_budget(self.seed);
        self.peek_box.active = true;
        self.peek_box.stage = PeekBoxStage::Hide;
        self.peek_box.stage_ms = 0;
        self.peek_box.total_hide_ms = 0;
        self.peek_box.hide_budget_ms = budget;
        self.peek_box.swat_count = 0;
        self.peek_box.swat_cooldown_ms = 0;
        self.peek_box.idle_ground_ms = 0;
        self.wake_behavior(now);
        self.current_rig = None;
        let mut effects = Vec::new();
        if let Some(snd) = self.try_emit_sound(SoundCue::BoxRustle, 0.65, now) {
            effects.push(snd);
        }
        effects.push(Effect::Present);
        effects
    }

    /// 在 `Hide` 阶段触发一次箱口探爪拍人 `Swat`（带音效与俏皮台词信号）。
    pub(super) fn trigger_peek_box_swat(&mut self, now: MonoMs) -> Vec<Effect> {
        if !self.peek_box.active || self.peek_box.stage != PeekBoxStage::Hide {
            return Vec::new();
        }
        if self.peek_box_blocked() {
            self.exit_peek_box_safely();
            return Vec::new();
        }
        self.peek_box.stage = PeekBoxStage::Swat;
        self.peek_box.stage_ms = 0;
        self.peek_box.swat_count = self.peek_box.swat_count.saturating_add(1);
        self.milestones.note_peek_box_swat();
        self.peek_box.swat_cooldown_ms = PEEK_BOX_SWAT_COOLDOWN_MS;
        self.rig_blender.apply_impulse(0.0, -55.0, 6.0);
        let mut effects = self.record_play_trust_and_habit(
            Some(crate::stats::bonding::PlayTrustKind::PeekBox),
            Some(crate::stats::habits::PlayHabitKind::PeekBox),
            now,
        );
        if let Some(snd) = self.try_emit_sound(SoundCue::Chirp, 0.70, now) {
            effects.push(snd);
        }
        if self.peek_box_allows_speech() {
            effects.push(Effect::Speak {
                text: String::new(),
                ms: 2_600,
                reason: Reason::Petted {
                    action: Action::Play,
                },
            });
        }
        effects.push(Effect::Present);
        effects
    }

    /// 触发惊喜蹦出 `Pop`（用户左键点击、超时或显式指令），给予喜悦/亲密反馈与台词信号。
    pub(super) fn trigger_peek_box_pop(&mut self, now: MonoMs) -> Vec<Effect> {
        if !self.peek_box.active || self.peek_box.stage == PeekBoxStage::Pop {
            return Vec::new();
        }
        if self.peek_box_blocked() {
            self.exit_peek_box_safely();
            return Vec::new();
        }
        self.peek_box.stage = PeekBoxStage::Pop;
        self.peek_box.stage_ms = 0;
        self.stats.apply(Action::Play);
        self.affect.apply_impulse(AffectChannel::Joy, 0.26);
        self.rig_blender.apply_impulse(0.0, -140.0, 10.0);
        let mut effects = self.record_play_trust_and_habit(
            Some(crate::stats::bonding::PlayTrustKind::PeekBox),
            Some(crate::stats::habits::PlayHabitKind::PeekBox),
            now,
        );
        if let Some(snd) = self.try_emit_sound(SoundCue::BoxRustle, 0.75, now) {
            effects.push(snd);
        }
        if self.peek_box_allows_speech() {
            effects.push(Effect::Speak {
                text: String::new(),
                ms: 2_800,
                reason: Reason::Petted {
                    action: Action::Play,
                },
            });
        }
        effects.push(Effect::Present);
        effects
    }

    /// 安全退出躲猫猫并触发纸箱道具退场。
    pub(super) fn exit_peek_box_safely(&mut self) {
        if self.peek_box.active {
            self.peek_box.active = false;
            self.peek_box.stage = PeekBoxStage::Hide;
            self.peek_box.stage_ms = 0;
            self.peek_box.total_hide_ms = 0;
            self.peek_box.swat_cooldown_ms = 0;
            self.peek_box.auto_cooldown_ms = PEEK_BOX_AUTO_COOLDOWN_MS;
            if self
                .stage_prop
                .current()
                .is_some_and(|sp| sp.kind == PropKind::PeekBox)
            {
                self.stage_prop.interrupt();
            }
            self.current_rig = None;
        }
        self.peek_box.idle_ground_ms = 0;
    }

    fn peek_box_allows_speech(&self) -> bool {
        !self.perception.is_quiet()
            && !self.cover.is_active()
            && !self.perception.password_focus
            && !self.pomodoro.is_quiet_focus()
    }

    fn cursor_near_box_opening(&self) -> bool {
        let Some(cursor) = self.cursor.or(self.perception.cursor) else {
            return false;
        };
        let scale = safe_scale(self.scale);
        let cx = self.pos.x.saturating_add(self.size.x / 2) as f32;
        let cy = self.pos.y.saturating_add(self.size.y / 2) as f32;
        let dist = (cursor.x as f32 - cx).hypot(cursor.y as f32 - cy);
        dist.is_finite() && dist <= PEEK_BOX_SWAT_RANGE_PX * scale
    }

    /// 每拍推进纸箱躲猫猫三段演出、鼠标靠近箱口感应与低频自主触发。
    pub(super) fn tick_peek_box(&mut self, now: MonoMs, dt_ms: u64) -> Vec<Effect> {
        if self.peek_box.auto_cooldown_ms > 0 {
            self.peek_box.auto_cooldown_ms = self.peek_box.auto_cooldown_ms.saturating_sub(dt_ms);
        }

        if !self.peek_box.active {
            let can_auto = !self.peek_box_blocked()
                && !self.perception.is_quiet()
                && !self.pomodoro.is_quiet_focus()
                && self.behavior.current == Behavior::Idle
                && self.support.is_none_or(|s| s.is_work_floor())
                && self.stats.needs().fatigue < PEEK_BOX_AUTO_MAX_FATIGUE;
            if can_auto {
                self.peek_box.idle_ground_ms = self.peek_box.idle_ground_ms.saturating_add(dt_ms);
                if self.peek_box.auto_cooldown_ms == 0
                    && self.peek_box.idle_ground_ms >= PEEK_BOX_AUTO_IDLE_MIN_MS
                {
                    return self.start_peek_box(now);
                }
            } else {
                self.peek_box.idle_ground_ms = 0;
            }
            return Vec::new();
        }

        if self.peek_box_blocked() {
            self.exit_peek_box_safely();
            return Vec::new();
        }

        self.peek_box.stage_ms = self.peek_box.stage_ms.saturating_add(dt_ms);
        self.peek_box.swat_cooldown_ms = self.peek_box.swat_cooldown_ms.saturating_sub(dt_ms);

        match self.peek_box.stage {
            PeekBoxStage::Hide => {
                self.peek_box.total_hide_ms = self.peek_box.total_hide_ms.saturating_add(dt_ms);
                if self.peek_box.total_hide_ms >= self.peek_box.hide_budget_ms {
                    return self.trigger_peek_box_pop(now);
                }
                if self.peek_box.swat_cooldown_ms == 0 && self.cursor_near_box_opening() {
                    return self.trigger_peek_box_swat(now);
                }
            }
            PeekBoxStage::Swat => {
                self.peek_box.total_hide_ms = self.peek_box.total_hide_ms.saturating_add(dt_ms);
                if self.peek_box.stage_ms >= PEEK_BOX_SWAT_MS {
                    self.peek_box.stage = PeekBoxStage::Hide;
                    self.peek_box.stage_ms = 0;
                }
            }
            PeekBoxStage::Pop => {
                if self.peek_box.stage_ms >= PEEK_BOX_POP_MS {
                    // 正常演出收尾：退出活跃态，交由 `StagePropState::sync(None, dt)` 平滑退场。
                    self.peek_box.active = false;
                    self.peek_box.stage = PeekBoxStage::Hide;
                    self.peek_box.stage_ms = 0;
                    self.peek_box.total_hide_ms = 0;
                    self.peek_box.swat_cooldown_ms = 0;
                    self.peek_box.auto_cooldown_ms = PEEK_BOX_AUTO_COOLDOWN_MS;
                }
            }
        }
        Vec::new()
    }

    /// 供 `World::raw_pose` 采样当前躲猫猫姿态（覆盖非物理态普通待机姿态）。
    pub(super) fn sample_active_peek_box_pose(&self) -> Option<crate::pose::Pose> {
        if !self.peek_box.active || self.behavior.is_physical() {
            return None;
        }
        let (mut pose, _) = sample_peek_box(self.peek_box.stage(), self.peek_box.stage_t_sec());
        pose.collar = self.collar;
        pose.flip = self.behavior.facing_left;
        Some(pose)
    }

    /// 供 `World::tick` 同步 `StagePropState` 所需的 `PropKind::PeekBox` 连续参数。
    pub(super) fn peek_box_prop_param(&self) -> Option<f32> {
        self.peek_box.encoded_param()
    }
}
