//! 「桌面专注呼吸引导」纯内核 4-4-4-4 方块呼吸状态机（ID-76）：吸气-屏息-呼气-屏息节拍推进、猫咪呼吸微动姿态联动、6 类静默门控与玩耍模式互斥。

use std::f32::consts::PI;

use crate::affect::AffectChannel;

use super::*;

/// 4-4-4-4 方块呼吸单阶段时长（毫秒，4 秒）。
pub const BREATHING_PHASE_MS: u64 = 4_000;
/// 单轮 4-4-4-4 方块呼吸总时长（毫秒，16 秒）。
pub const BREATHING_CYCLE_MS: u64 = BREATHING_PHASE_MS * 4;
/// 默认呼吸引导轮次（4 轮共 64 秒）。
pub const BREATHING_DEFAULT_CYCLES: u8 = 4;
/// 自然完成呼吸引导后的温和结束气泡时长（毫秒）。
const BREATHING_COMPLETE_SPEAK_MS: u64 = 4_000;
/// 自然完成呼吸引导时的规则放松文案。
const BREATHING_COMPLETE_TEXT: &str = "呼——吸气吐气都慢下来了，真舒服~";

/// 4-4-4-4 方块呼吸的四个阶段。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum BreathingPhase {
    #[default]
    Inhale,
    HoldIn,
    Exhale,
    HoldOut,
}

impl BreathingPhase {
    /// 稳定协议字符串标签（`inhale|hold_in|exhale|hold_out`）。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Inhale => "inhale",
            Self::HoldIn => "hold_in",
            Self::Exhale => "exhale",
            Self::HoldOut => "hold_out",
        }
    }

    /// 推进到同一轮内的下一阶段；`HoldOut` 结束时返回 `None` 表示进入下一轮或完结。
    pub const fn next(self) -> Option<Self> {
        match self {
            Self::Inhale => Some(Self::HoldIn),
            Self::HoldIn => Some(Self::Exhale),
            Self::Exhale => Some(Self::HoldOut),
            Self::HoldOut => None,
        }
    }

    const fn index(self) -> u64 {
        match self {
            Self::Inhale => 0,
            Self::HoldIn => 1,
            Self::Exhale => 2,
            Self::HoldOut => 3,
        }
    }
}

/// 供 `pet-art`、`win-ui` 与控制面直连的只读呼吸引导状态快照。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BreathingSnapshot {
    pub active: bool,
    pub phase: BreathingPhase,
    /// 当前阶段归一化进度（严格有限值并钳位在 `0.0..=1.0`）。
    pub phase_progress: f32,
    /// 距本次呼吸引导自然结束的剩余秒数（向上取整，未激活时为 `0`）。
    pub remaining_secs: u32,
    /// 当前轮次（1-based；未激活时为 `0`）。
    pub cycle: u8,
    /// 本次呼吸引导总轮次（默认 `4` 轮共 64 秒）。
    pub total_cycles: u8,
}

/// `World` 内部持有的呼吸引导状态（仅驻留内存，不写入 `Snapshot`）。
#[derive(Debug, Clone)]
pub(super) struct BreathingState {
    active: bool,
    phase: BreathingPhase,
    phase_elapsed_ms: u64,
    cycle: u8,
    total_cycles: u8,
}

impl Default for BreathingState {
    fn default() -> Self {
        Self::new()
    }
}

impl BreathingState {
    pub(super) fn new() -> Self {
        Self {
            active: false,
            phase: BreathingPhase::Inhale,
            phase_elapsed_ms: 0,
            cycle: 0,
            total_cycles: BREATHING_DEFAULT_CYCLES,
        }
    }

    pub(super) fn is_active(&self) -> bool {
        self.active
    }

    fn reset(&mut self) {
        self.active = false;
        self.phase = BreathingPhase::Inhale;
        self.phase_elapsed_ms = 0;
        self.cycle = 0;
    }

    fn start(&mut self, total_cycles: u8) {
        self.active = true;
        self.phase = BreathingPhase::Inhale;
        self.phase_elapsed_ms = 0;
        self.cycle = 1;
        self.total_cycles = total_cycles.max(1);
    }

    fn phase_progress(&self) -> f32 {
        if !self.active {
            return 0.0;
        }
        let raw = self.phase_elapsed_ms as f32 / BREATHING_PHASE_MS as f32;
        if raw.is_finite() {
            raw.clamp(0.0, 1.0)
        } else {
            0.0
        }
    }

    fn remaining_secs(&self) -> u32 {
        if !self.active || self.cycle == 0 || self.total_cycles == 0 {
            return 0;
        }
        let total_ms = u64::from(self.total_cycles).saturating_mul(BREATHING_CYCLE_MS);
        let done_cycles_ms =
            u64::from(self.cycle.saturating_sub(1)).saturating_mul(BREATHING_CYCLE_MS);
        let done_phases_ms = self.phase.index().saturating_mul(BREATHING_PHASE_MS);
        let done_ms = done_cycles_ms
            .saturating_add(done_phases_ms)
            .saturating_add(self.phase_elapsed_ms.min(BREATHING_PHASE_MS));
        let remaining_ms = total_ms.saturating_sub(done_ms);
        remaining_ms.div_ceil(1_000).min(u64::from(u32::MAX)) as u32
    }

    fn inactive_snapshot(&self) -> BreathingSnapshot {
        BreathingSnapshot {
            active: false,
            phase: BreathingPhase::Inhale,
            phase_progress: 0.0,
            remaining_secs: 0,
            cycle: 0,
            total_cycles: self.total_cycles.max(1),
        }
    }

    fn snapshot(&self) -> BreathingSnapshot {
        if !self.active {
            return self.inactive_snapshot();
        }
        BreathingSnapshot {
            active: true,
            phase: self.phase,
            phase_progress: self.phase_progress(),
            remaining_secs: self.remaining_secs(),
            cycle: self.cycle,
            total_cycles: self.total_cycles.max(1),
        }
    }
}

fn smooth01(t: f32) -> f32 {
    let u = if t.is_finite() {
        t.clamp(0.0, 1.0)
    } else {
        0.0
    };
    u * u * (3.0 - 2.0 * u)
}

fn finite_clamp(v: f32, lo: f32, hi: f32) -> f32 {
    if v.is_finite() {
        v.clamp(lo, hi)
    } else {
        0.0_f32.clamp(lo, hi)
    }
}

impl World {
    /// 当前是否处于桌面专注呼吸引导激活态（命中静默门控时返回 `false`）。
    pub fn breathing_active(&self) -> bool {
        self.breathing.is_active() && !self.breathing_blocked()
    }

    /// 导出只读呼吸引导状态快照（命中静默/隐私门控时 `active` 立即返回 `false`）。
    pub fn breathing_snapshot(&self) -> BreathingSnapshot {
        if self.breathing_blocked() {
            self.breathing.inactive_snapshot()
        } else {
            self.breathing.snapshot()
        }
    }

    /// 6 类静默/隐私门控：密码框或隐私捂眼、全屏、首次开箱、退场离场、拎起/拖拽态或睡眠态。
    pub(super) fn breathing_blocked(&self) -> bool {
        self.perception.password_focus
            || self.cover.is_active()
            || self.perception.has_fullscreen()
            || self.onboard.is_some()
            || self.depart.is_some()
            || self.behavior.is_held()
            || self.behavior.current == Behavior::Sleep
    }

    /// 静默中止并重置呼吸引导状态（不发气泡、不发音效）。
    pub(super) fn exit_breathing_safely(&mut self) {
        self.breathing.reset();
    }

    /// 处理 `Event::ToggleBreathingGuide`：`Some(true)` 开启、`Some(false)` 关闭、`None` 切换。
    pub(super) fn handle_toggle_breathing_guide(&mut self, enable: Option<bool>) -> Vec<Effect> {
        let want_on = match enable {
            Some(flag) => flag,
            None => !self.breathing.is_active(),
        };
        if !want_on {
            if self.breathing.is_active() {
                self.exit_breathing_safely();
                return vec![Effect::Present];
            }
            return Vec::new();
        }
        if self.breathing_blocked() {
            self.exit_breathing_safely();
            return Vec::new();
        }
        if self.breathing.is_active() {
            return vec![Effect::Present];
        }
        // 与互动玩耍模式干净互斥：启动呼吸引导时主动退出激光、纸箱、毛线球与小水碗。
        self.exit_laser_safely(true);
        self.exit_peek_box_safely();
        self.exit_yarn_safely();
        self.exit_water_bowl_safely();
        self.breathing.start(BREATHING_DEFAULT_CYCLES);
        vec![Effect::Present]
    }

    /// 每拍推进 4-4-4-4 呼吸引导状态机；命中静默门控立即静默中止，自然结束时给予温和放松反馈并自动退出。
    pub(super) fn tick_breathing(&mut self, now: MonoMs, dt_ms: u64) -> Vec<Effect> {
        if !self.breathing.is_active() {
            return Vec::new();
        }
        if self.breathing_blocked() {
            self.exit_breathing_safely();
            return vec![Effect::Present];
        }
        if dt_ms == 0 {
            return Vec::new();
        }
        self.breathing.phase_elapsed_ms = self.breathing.phase_elapsed_ms.saturating_add(dt_ms);
        while self.breathing.phase_elapsed_ms >= BREATHING_PHASE_MS {
            self.breathing.phase_elapsed_ms -= BREATHING_PHASE_MS;
            if let Some(next_phase) = self.breathing.phase.next() {
                self.breathing.phase = next_phase;
            } else if self.breathing.cycle < self.breathing.total_cycles {
                self.breathing.cycle = self.breathing.cycle.saturating_add(1);
                self.breathing.phase = BreathingPhase::Inhale;
            } else {
                return self.finish_breathing_naturally(now);
            }
        }
        Vec::new()
    }

    fn finish_breathing_naturally(&mut self, now: MonoMs) -> Vec<Effect> {
        self.exit_breathing_safely();
        self.affect.apply_impulse(AffectChannel::Joy, 0.16);
        let mut effects = Vec::with_capacity(3);
        if !self.perception.is_quiet() && !self.do_not_disturb {
            if let Some(snd) = self.try_emit_sound(SoundCue::Purr, 0.55, now) {
                effects.push(snd);
            }
            let text = BREATHING_COMPLETE_TEXT.to_string();
            self.say_with_kind(
                text.clone(),
                crate::behavior::SpeechKind::Passive,
                now,
                BREATHING_COMPLETE_SPEAK_MS,
            );
            effects.push(Effect::Speak {
                text,
                ms: BREATHING_COMPLETE_SPEAK_MS,
                reason: Reason::Petted {
                    action: Action::Stretch,
                },
            });
        }
        effects.push(Effect::Present);
        effects
    }

    /// 呼吸引导激活期间在纯内核姿态层温和叠加猫咪呼吸节律微动，所有浮点输出严格有限并钳位。
    pub(super) fn apply_breathing_pose(&self, pose: &mut crate::pose::Pose) {
        if !self.breathing_active() || self.behavior.is_physical() {
            return;
        }
        let p = self.breathing.phase_progress();
        let u = smooth01(p);
        match self.breathing.phase {
            BreathingPhase::Inhale => {
                // 吸气：微微抬头舒展胸口，眼神柔和清醒。
                pose.body_dy = finite_clamp(pose.body_dy - u * 2.2, -24.0, 24.0);
                pose.body_squash = finite_clamp(pose.body_squash + u * 0.045, 0.85, 1.15);
                pose.head_dy = finite_clamp(pose.head_dy - u * 2.0, -20.0, 20.0);
                pose.head_tilt = finite_clamp(pose.head_tilt - u * 2.0, -25.0, 25.0);
                pose.neck_stretch = finite_clamp(pose.neck_stretch + u * 0.12, 0.0, 1.0);
                pose.tail_lift = finite_clamp(pose.tail_lift + u * 4.0, -45.0, 45.0);
            }
            BreathingPhase::HoldIn => {
                // 吸后屏息：保持轻盈舒展稳态，辅以极微弱悬浮呼吸起伏。
                let pulse = (u * PI).sin();
                pose.body_dy = finite_clamp(pose.body_dy - (2.2 + pulse * 0.3), -24.0, 24.0);
                pose.body_squash = finite_clamp(pose.body_squash + 0.045, 0.85, 1.15);
                pose.head_dy = finite_clamp(pose.head_dy - 2.0, -20.0, 20.0);
                pose.head_tilt = finite_clamp(pose.head_tilt - 2.0, -25.0, 25.0);
                pose.neck_stretch = finite_clamp(pose.neck_stretch + 0.12, 0.0, 1.0);
                pose.tail_lift = finite_clamp(pose.tail_lift + 4.0, -45.0, 45.0);
            }
            BreathingPhase::Exhale => {
                // 呼气：身体平滑沉降放松，轻眯眼并带缓慢呼噜感。
                let inv = 1.0 - u;
                pose.body_dy = finite_clamp(pose.body_dy - inv * 2.2 + u * 1.0, -24.0, 24.0);
                pose.body_squash =
                    finite_clamp(pose.body_squash + inv * 0.045 - u * 0.03, 0.85, 1.15);
                pose.head_dy = finite_clamp(pose.head_dy - inv * 2.0 + u * 1.2, -20.0, 20.0);
                pose.head_tilt = finite_clamp(pose.head_tilt - inv * 2.0 + u * 2.5, -25.0, 25.0);
                let droop = (1.0 - u * 0.62).clamp(0.32, 1.0);
                pose.eye_open = finite_clamp(pose.eye_open.min(droop), 0.0, 1.0);
                pose.lower_lid = finite_clamp(pose.lower_lid.max(u * 0.45), 0.0, 1.0);
                pose.blush = finite_clamp(pose.blush + u * 0.15, 0.0, 1.0);
                pose.ear_l = finite_clamp(pose.ear_l - u * 2.5, -35.0, 35.0);
                pose.ear_r = finite_clamp(pose.ear_r - u * 2.5, -35.0, 35.0);
            }
            BreathingPhase::HoldOut => {
                // 呼后静息：保持松弛沉静，后半段柔和过渡回吸气起点。
                let settle = 1.0 - u * 0.35;
                pose.body_dy = finite_clamp(pose.body_dy + settle * 1.0, -24.0, 24.0);
                pose.body_squash = finite_clamp(pose.body_squash - settle * 0.03, 0.85, 1.15);
                pose.head_dy = finite_clamp(pose.head_dy + settle * 1.2, -20.0, 20.0);
                pose.head_tilt = finite_clamp(pose.head_tilt + settle * 2.5, -25.0, 25.0);
                let rest_eye = (1.0 - settle * 0.55).clamp(0.38, 1.0);
                pose.eye_open = finite_clamp(pose.eye_open.min(rest_eye), 0.0, 1.0);
                pose.lower_lid = finite_clamp(pose.lower_lid.max(settle * 0.35), 0.0, 1.0);
                pose.ear_l = finite_clamp(pose.ear_l - settle * 2.0, -35.0, 35.0);
                pose.ear_r = finite_clamp(pose.ear_r - settle * 2.0, -35.0, 35.0);
            }
        }
    }
}
