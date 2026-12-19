//! 「窗台晒太阳打盹」与「猫抓板解压」环境互动状态机（ID-54）：午后暖阳小憩、高频打字掏出猫抓板解压，带全屏/隐私/免打扰与道具互斥门控。

use crate::{affect::AffectChannel, event::WeatherKind, pose::BodyMode};

use super::*;

/// 晒太阳打盹渐显时长（毫秒）。
pub const SUNBATH_FADE_IN_MS: u64 = 1_200;
/// 单次晒太阳小憩最长持续时长（毫秒）。
pub const SUNBATH_DURATION_MS: u64 = 20_000;
/// 自动触发晒太阳所需的空闲暖阳连续时长（毫秒）。
pub const SUNBATH_AUTO_IDLE_MS: u64 = 4_000;
/// 自动晒太阳冷却时长（毫秒）。
pub const SUNBATH_AUTO_COOLDOWN_MS: u64 = 180_000;
/// 晒太阳期间缓慢恢复精力与喜悦的节拍间隔（毫秒）。
const SUNBATH_RECOVERY_INTERVAL_MS: u64 = 2_500;
/// 午后暖阳自动触发小时区间（含两端：13:00–16:59）。
pub const SUNBATH_AFTERNOON_START_HOUR: u8 = 13;
pub const SUNBATH_AFTERNOON_END_HOUR: u8 = 16;

/// 单次「猫抓板解压」演出时长（毫秒，落在 3.5–4.5 秒区间）。
pub const SCRATCH_DURATION_MS: u64 = 4_000;
/// 高频敲键盘自动触发猫抓板解压的统计时间窗（毫秒）。
pub const SCRATCH_KEY_WINDOW_MS: u64 = 10_000;
/// 统计窗内触发自动猫抓板解压所需的敲键次数阈值。
pub const SCRATCH_KEY_THRESHOLD: u16 = 24;
/// 自动猫抓板解压冷却时长（毫秒），避免高频打字期间反复打扰。
pub const SCRATCH_COOLDOWN_MS: u64 = 180_000;
/// 猫抓板抓挠轻快节拍音效间隔（毫秒）。
const SCRATCH_TAP_INTERVAL_MS: u64 = 260;

/// 当前正在进行的环境互动类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnvActKind {
    None,
    Sunbath,
    ScratchBreak,
}

impl EnvActKind {
    /// 稳定协议字符串标签（`none|sunbath|scratch`）。
    pub const fn as_str(self) -> &'static str {
        match self {
            EnvActKind::None => "none",
            EnvActKind::Sunbath => "sunbath",
            EnvActKind::ScratchBreak => "scratch",
        }
    }
}

/// 供控制面与测试查询的只读环境互动状态快照。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EnvActStatus {
    pub kind: EnvActKind,
    pub sunbath_active: bool,
    pub sunbath_intensity: f32,
    pub scratch_active: bool,
    pub remaining_ms: u64,
    pub sunbath_sessions: u32,
    pub scratch_sessions: u32,
}

/// `World` 内部持有的晒太阳与猫抓板解压状态（仅驻留内存，不写入 `Snapshot`）。
#[derive(Debug, Clone)]
pub(super) struct EnvActState {
    kind: EnvActKind,
    elapsed_ms: u64,
    sunbath_intensity: f32,
    sun_idle_ms: u64,
    last_sunbath_end_at: Option<MonoMs>,
    last_recovery_at: Option<MonoMs>,
    key_window_start: Option<MonoMs>,
    key_count_in_window: u16,
    last_scratch_end_at: Option<MonoMs>,
    last_tap_at: Option<MonoMs>,
    sunbath_sessions: u32,
    scratch_sessions: u32,
}

impl EnvActState {
    pub(super) fn new() -> Self {
        Self {
            kind: EnvActKind::None,
            elapsed_ms: 0,
            sunbath_intensity: 0.0,
            sun_idle_ms: 0,
            last_sunbath_end_at: None,
            last_recovery_at: None,
            key_window_start: None,
            key_count_in_window: 0,
            last_scratch_end_at: None,
            last_tap_at: None,
            sunbath_sessions: 0,
            scratch_sessions: 0,
        }
    }

    pub(super) fn is_active(&self) -> bool {
        self.kind != EnvActKind::None
    }

    pub(super) fn sunbath_active(&self) -> bool {
        self.kind == EnvActKind::Sunbath
    }

    pub(super) fn sunbath_intensity(&self) -> f32 {
        if self.kind == EnvActKind::Sunbath {
            self.sunbath_intensity
        } else {
            0.0
        }
    }

    pub(super) fn scratch_active(&self) -> bool {
        self.kind == EnvActKind::ScratchBreak
    }

    pub(super) fn sunbath_sessions(&self) -> u32 {
        self.sunbath_sessions
    }

    pub(super) fn scratch_sessions(&self) -> u32 {
        self.scratch_sessions
    }

    fn remaining_ms(&self) -> u64 {
        match self.kind {
            EnvActKind::None => 0,
            EnvActKind::Sunbath => SUNBATH_DURATION_MS.saturating_sub(self.elapsed_ms),
            EnvActKind::ScratchBreak => SCRATCH_DURATION_MS.saturating_sub(self.elapsed_ms),
        }
    }

    fn status(&self) -> EnvActStatus {
        EnvActStatus {
            kind: self.kind,
            sunbath_active: self.sunbath_active(),
            sunbath_intensity: self.sunbath_intensity(),
            scratch_active: self.scratch_active(),
            remaining_ms: self.remaining_ms(),
            sunbath_sessions: self.sunbath_sessions,
            scratch_sessions: self.scratch_sessions,
        }
    }
}

impl World {
    /// 当前是否处于「窗台晒太阳打盹」状态。
    pub fn sunbath_active(&self) -> bool {
        self.env_act.sunbath_active() && !self.env_act_blocked()
    }

    /// 只读暖阳光斑强度（`0.0..=1.0`），供渲染层叠加晒太阳暖光斑。
    pub fn sunbath_intensity(&self) -> f32 {
        if self.sunbath_active() {
            self.env_act.sunbath_intensity()
        } else {
            0.0
        }
    }

    /// 当前是否处于「猫抓板解压」演出状态。
    pub fn scratch_break_active(&self) -> bool {
        self.env_act.scratch_active() && !self.env_act_blocked()
    }

    /// 导出只读环境互动状态快照（供控制面与单测查询）。
    pub fn env_act_status(&self) -> EnvActStatus {
        if self.env_act_blocked() {
            EnvActStatus {
                kind: EnvActKind::None,
                sunbath_active: false,
                sunbath_intensity: 0.0,
                scratch_active: false,
                remaining_ms: 0,
                sunbath_sessions: self.env_act.sunbath_sessions,
                scratch_sessions: self.env_act.scratch_sessions,
            }
        } else {
            self.env_act.status()
        }
    }

    /// 当前是否命中晒太阳 / 猫抓板解压的安全与互斥门控。
    pub(super) fn env_act_blocked(&self) -> bool {
        self.perception.has_fullscreen()
            || self.perception.password_focus
            || self.cover.is_active()
            || self.onboard.is_some()
            || self.depart.is_some()
            || self.do_not_disturb
            || self.pomodoro.is_quiet_focus()
            || self.behavior.is_physical()
            || self.laser_active()
            || self.peek_box_active()
            || self.treat_active()
            || self.yarn_active()
    }

    /// 安全退出当前晒太阳或猫抓板解压演出。
    pub(super) fn exit_env_act_safely(&mut self) {
        let now = self.last_mono.unwrap_or(self.last_tick);
        match self.env_act.kind {
            EnvActKind::Sunbath => {
                self.env_act.last_sunbath_end_at = Some(now);
            }
            EnvActKind::ScratchBreak => {
                self.env_act.last_scratch_end_at = Some(now);
            }
            EnvActKind::None => {}
        }
        self.env_act.kind = EnvActKind::None;
        self.env_act.elapsed_ms = 0;
        self.env_act.sunbath_intensity = 0.0;
        self.env_act.sun_idle_ms = 0;
        self.env_act.last_tap_at = None;
        if self
            .stage_prop
            .current()
            .is_some_and(|sp| sp.kind == PropKind::ScratchPost)
        {
            self.stage_prop.interrupt();
        }
        self.current_rig = None;
    }

    /// 记录一次键盘敲击，用于检测高频打字以自动触发猫抓板解压。
    pub(super) fn note_env_key_press(&mut self) {
        let now = self.last_mono.unwrap_or(self.last_tick);
        match self.env_act.key_window_start {
            Some(start) if now.0.saturating_sub(start.0) <= SCRATCH_KEY_WINDOW_MS => {
                self.env_act.key_count_in_window =
                    self.env_act.key_count_in_window.saturating_add(1);
            }
            _ => {
                self.env_act.key_window_start = Some(now);
                self.env_act.key_count_in_window = 1;
            }
        }
    }

    /// 处理显式 `Event::Sunbath` 触发。
    pub(super) fn handle_sunbath_start(&mut self) -> Vec<Effect> {
        let now = self.last_mono.unwrap_or(self.last_tick);
        self.start_sunbath(now)
    }

    /// 处理显式 `Event::ScratchBreak` 触发。
    pub(super) fn handle_scratch_break_start(&mut self) -> Vec<Effect> {
        let now = self.last_mono.unwrap_or(self.last_tick);
        self.start_scratch_break(now)
    }

    /// 处理显式 `Event::StopEnvAct` 停止命令。
    pub(super) fn handle_env_act_stop(&mut self) -> Vec<Effect> {
        self.exit_env_act_safely();
        vec![Effect::Present]
    }

    fn start_sunbath(&mut self, now: MonoMs) -> Vec<Effect> {
        if self.env_act_blocked() {
            self.exit_env_act_safely();
            return Vec::new();
        }
        self.env_act.kind = EnvActKind::Sunbath;
        self.env_act.elapsed_ms = 0;
        self.env_act.sunbath_intensity = 0.25;
        self.env_act.sun_idle_ms = 0;
        self.env_act.last_recovery_at = Some(now);
        self.env_act.sunbath_sessions = self.env_act.sunbath_sessions.saturating_add(1);
        self.affect.apply_impulse(AffectChannel::Joy, 0.12);
        vec![Effect::Present]
    }

    fn start_scratch_break(&mut self, now: MonoMs) -> Vec<Effect> {
        if self.env_act_blocked() || self.behavior.current == Behavior::Sleep {
            self.exit_env_act_safely();
            return Vec::new();
        }
        self.leave_nest_gracefully();
        self.exit_peer_skit_safely();
        self.env_act.kind = EnvActKind::ScratchBreak;
        self.env_act.elapsed_ms = 0;
        self.env_act.sunbath_intensity = 0.0;
        self.env_act.key_count_in_window = 0;
        self.env_act.last_tap_at = None;
        self.env_act.scratch_sessions = self.env_act.scratch_sessions.saturating_add(1);
        self.wake_behavior(now);

        let mut effects = Vec::new();
        if let Some(snd) = self.try_emit_sound(SoundCue::KeyTap, 0.50, now) {
            self.env_act.last_tap_at = Some(now);
            effects.push(snd);
        }
        if !self.perception.is_quiet()
            && !self.cover.is_active()
            && !self.perception.password_focus
            && !self.pomodoro.is_quiet_focus()
            && !self.do_not_disturb
        {
            effects.push(Effect::Speak {
                text: "陪你一起解压！".to_string(),
                ms: 2_600,
                reason: Reason::Petted {
                    action: Action::Play,
                },
            });
        }
        effects.push(Effect::Present);
        effects
    }

    fn is_warm_sun_window(&self) -> bool {
        if self.weather.kind() == WeatherKind::Sunbeam {
            return true;
        }
        self.behavior.local_hour().is_some_and(|h| {
            (SUNBATH_AFTERNOON_START_HOUR..=SUNBATH_AFTERNOON_END_HOUR).contains(&h)
        })
    }

    /// 每拍推进晒太阳与猫抓板解压的自动触发、时长收尾与节拍反馈。
    pub(super) fn tick_env_act(&mut self, now: MonoMs, dt_ms: u64) -> Vec<Effect> {
        if self.env_act_blocked() {
            if self.env_act.is_active() {
                self.exit_env_act_safely();
            }
            self.env_act.sun_idle_ms = 0;
            return Vec::new();
        }

        let mut effects = Vec::new();
        match self.env_act.kind {
            EnvActKind::Sunbath => {
                self.env_act.elapsed_ms = self.env_act.elapsed_ms.saturating_add(dt_ms);
                let dt = (dt_ms as f32 / 1000.0).min(0.25);
                let fade = 1000.0 / SUNBATH_FADE_IN_MS as f32;
                self.env_act.sunbath_intensity =
                    (self.env_act.sunbath_intensity + dt * fade).clamp(0.0, 1.0);

                let recovery_due = self
                    .env_act
                    .last_recovery_at
                    .is_none_or(|t| now.0.saturating_sub(t.0) >= SUNBATH_RECOVERY_INTERVAL_MS);
                if recovery_due {
                    self.env_act.last_recovery_at = Some(now);
                    self.stats.apply(Action::Stretch);
                    self.affect.apply_impulse(AffectChannel::Joy, 0.06);
                }

                if self.env_act.elapsed_ms >= SUNBATH_DURATION_MS {
                    self.exit_env_act_safely();
                }
            }
            EnvActKind::ScratchBreak => {
                self.env_act.elapsed_ms = self.env_act.elapsed_ms.saturating_add(dt_ms);
                let tap_due = self
                    .env_act
                    .last_tap_at
                    .is_none_or(|t| now.0.saturating_sub(t.0) >= SCRATCH_TAP_INTERVAL_MS);
                if tap_due && let Some(snd) = self.try_emit_sound(SoundCue::KeyTap, 0.48, now) {
                    self.env_act.last_tap_at = Some(now);
                    effects.push(snd);
                }
                if self.env_act.elapsed_ms >= SCRATCH_DURATION_MS {
                    self.affect.apply_impulse(AffectChannel::Joy, 0.18);
                    self.exit_env_act_safely();
                }
            }
            EnvActKind::None => {
                // 1. 高频敲键盘自动触发「猫抓板解压」（优先于午后晒太阳）。
                if let Some(start) = self.env_act.key_window_start
                    && now.0.saturating_sub(start.0) > SCRATCH_KEY_WINDOW_MS
                {
                    self.env_act.key_window_start = None;
                    self.env_act.key_count_in_window = 0;
                }
                let scratch_ready = self
                    .env_act
                    .last_scratch_end_at
                    .is_none_or(|t| now.0.saturating_sub(t.0) >= SCRATCH_COOLDOWN_MS);
                if scratch_ready
                    && self.behavior.current == Behavior::Idle
                    && self.env_act.key_count_in_window >= SCRATCH_KEY_THRESHOLD
                {
                    effects.extend(self.start_scratch_break(now));
                    return effects;
                }

                // 2. 午后暖阳时段或晴光微天气下空闲自动进入「窗台晒太阳打盹」。
                let sunbath_ready = self
                    .env_act
                    .last_sunbath_end_at
                    .is_none_or(|t| now.0.saturating_sub(t.0) >= SUNBATH_AUTO_COOLDOWN_MS);
                if sunbath_ready
                    && self.behavior.current == Behavior::Idle
                    && self.is_warm_sun_window()
                {
                    self.env_act.sun_idle_ms = self.env_act.sun_idle_ms.saturating_add(dt_ms);
                    if self.env_act.sun_idle_ms >= SUNBATH_AUTO_IDLE_MS {
                        effects.extend(self.start_sunbath(now));
                    }
                } else {
                    self.env_act.sun_idle_ms = 0;
                }
            }
        }
        effects
    }

    /// 供 `tick.rs` 挂载 `PropKind::ScratchPost` 道具，结束后自动平滑退场。
    pub(super) fn scratch_prop_param(&self) -> Option<(PropKind, f32)> {
        if !self.scratch_break_active() {
            return None;
        }
        let progress =
            (self.env_act.elapsed_ms as f32 / SCRATCH_DURATION_MS as f32).clamp(0.0, 1.0);
        Some((PropKind::ScratchPost, progress))
    }

    /// 采样猫抓板解压期间的交替挠爪姿态。
    pub(super) fn sample_active_scratch_pose(&self) -> Option<crate::pose::Pose> {
        if !self.scratch_break_active() {
            return None;
        }
        let t = self.env_act.elapsed_ms as f32 / 1000.0;
        let phase = t * 14.0;
        let mut pose = crate::pose::Pose {
            mode: BodyMode::Sit,
            flip: self.behavior.facing_left,
            prop: crate::pose::Prop::ScratchPost,
            collar: self.collar,
            eye_open: 0.92,
            head_tilt: (phase * 0.5).sin() * 4.0,
            body_dy: -(phase.sin().abs()) * 2.4,
            paw_lift: [phase.sin().max(0.0) * 18.0, (-phase.sin()).max(0.0) * 18.0],
            tail_lift: 14.0,
            tail_wag: (phase * 0.7).sin() * 14.0,
            ..crate::pose::Pose::default()
        };
        self.apply_expression(&mut pose);
        Some(pose)
    }

    /// 晒太阳打盹期间叠加温暖舒展眯眼姿态调制。
    pub(super) fn apply_sunbath_pose(&self, pose: &mut crate::pose::Pose) {
        let intensity = self.sunbath_intensity();
        if intensity <= 0.02 {
            return;
        }
        pose.mode = BodyMode::Lie;
        pose.eye_open = pose.eye_open.min((1.0 - intensity * 0.85).clamp(0.12, 1.0));
        pose.head_tilt += intensity * 3.5;
        pose.ear_l -= intensity * 3.0;
        pose.ear_r -= intensity * 3.0;
        pose.tail_lift *= 1.0 - intensity * 0.5;
    }
}
