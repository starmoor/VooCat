//! 「桌面猫窝小基地」纯内核锚点状态机（ID-57）：支持桌面摆放与收回、困倦/深夜/番茄钟专注期优先归巢蜷睡、温和回血与跨玩法严格互斥。

use crate::{affect::AffectChannel, pose::BodyMode};

use super::*;

/// 入窝后舒适蜷睡进度渐显时长（毫秒）。
pub const NEST_COZY_RAMP_MS: u64 = 1_500;
/// 在猫窝内温和恢复精力与心情的节拍间隔（毫秒）。
pub const NEST_RECOVERY_INTERVAL_MS: u64 = 2_500;
/// 困倦/深夜/番茄钟静默专注期空闲多久后自动归巢（毫秒）。
pub const NEST_AUTO_IDLE_MS: u64 = 8_000;
/// 判定已抵达猫窝锚点的水平像素容差。
pub const NEST_ARRIVE_TOLERANCE_PX: i32 = 28;
/// 触发自动归巢的疲劳阈值。
const NEST_AUTO_FATIGUE_THRESHOLD: f32 = 55.0;

/// 供渲染层与控制面读取的只读桌面猫窝状态快照。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NestStatus {
    /// 猫窝当前是否在桌面可见摆放。
    pub placed: bool,
    /// 猫窝锚点横坐标（工作区物理像素）。
    pub anchor_x: i32,
    /// 猫咪当前是否在窝内蜷睡。
    pub occupied: bool,
    /// 入窝舒适蜷睡进度（`0.0..=1.0`）。
    pub cozy_progress: f32,
}

/// `World` 内部持有的桌面猫窝小基地状态（仅驻留内存，不写入 `Snapshot`）。
#[derive(Debug, Clone)]
pub(super) struct NestState {
    placed: bool,
    anchor_x: i32,
    occupied: bool,
    seeking: bool,
    cozy_progress: f32,
    idle_ms: u64,
    last_recovery_at: Option<MonoMs>,
}

impl NestState {
    pub(super) fn new() -> Self {
        Self {
            placed: false,
            anchor_x: 0,
            occupied: false,
            seeking: false,
            cozy_progress: 0.0,
            idle_ms: 0,
            last_recovery_at: None,
        }
    }

    pub(super) fn is_animating(&self) -> bool {
        self.placed && self.occupied && self.cozy_progress < 0.99
    }
}

impl World {
    /// 当前是否命中隐藏猫窝视觉的隐私/场景门控（全屏、密码框、遮挡捂眼、开箱、离场）。
    pub(super) fn nest_visual_hidden(&self) -> bool {
        self.perception.has_fullscreen()
            || self.perception.password_focus
            || self.cover.is_active()
            || self.onboard.is_some()
            || self.depart.is_some()
    }

    /// 当前是否禁止入窝蜷睡（含隐藏门控、拎起/物理态以及全部互斥活跃玩法）。
    pub(super) fn nest_nap_blocked(&self) -> bool {
        self.nest_visual_hidden()
            || self.behavior.is_held()
            || self.behavior.is_physical()
            || self.laser_active()
            || self.peek_box_active()
            || self.treat_active()
            || self.yarn_active()
            || self.scratch_break_active()
    }

    /// 猫咪当前是否正在桌面猫窝中蜷睡。
    pub fn nest_occupied(&self) -> bool {
        self.nest.placed && self.nest.occupied && !self.nest_nap_blocked()
    }

    /// 导出只读桌面猫窝状态快照；命中全屏/密码框/离场/开箱门控时即时隐藏猫窝视觉。
    pub fn nest_status(&self) -> NestStatus {
        if !self.nest.placed || self.nest_visual_hidden() {
            return NestStatus {
                placed: false,
                anchor_x: self.nest.anchor_x,
                occupied: false,
                cozy_progress: 0.0,
            };
        }
        if self.nest_nap_blocked() || !self.nest.occupied {
            return NestStatus {
                placed: true,
                anchor_x: self.nest.anchor_x,
                occupied: false,
                cozy_progress: 0.0,
            };
        }
        NestStatus {
            placed: true,
            anchor_x: self.nest.anchor_x,
            occupied: true,
            cozy_progress: self.nest.cozy_progress.clamp(0.0, 1.0),
        }
    }

    fn clamp_nest_anchor_x(&self, raw_x: Option<i32>) -> i32 {
        let area = self.area();
        let min_x = area.x;
        let max_x = area
            .x
            .saturating_add(area.w.saturating_sub(self.size.x))
            .max(min_x);
        match raw_x {
            Some(x) => x.clamp(min_x, max_x),
            None => max_x.saturating_sub(48).clamp(min_x, max_x),
        }
    }

    /// 优雅起身离窝（不清空已摆放的猫窝锚点，仅停止占窝与归巢寻路）。
    pub(super) fn leave_nest_gracefully(&mut self) {
        let was_occupied = self.nest.occupied;
        self.nest.occupied = false;
        self.nest.seeking = false;
        self.nest.cozy_progress = 0.0;
        self.nest.idle_ms = 0;
        if was_occupied {
            if self
                .stage_prop
                .current()
                .is_some_and(|sp| sp.kind == PropKind::Nest)
            {
                self.stage_prop.interrupt();
            }
            self.current_rig = None;
        }
    }

    /// 将猫窝锚点一键复位到指定横坐标（经工作区钳位），优雅离窝但不强行隐藏已摆放猫窝。
    pub(super) fn reset_nest_anchor_to(&mut self, x: i32) -> i32 {
        let clamped = self.clamp_nest_anchor_x(Some(x));
        self.leave_nest_gracefully();
        self.nest.anchor_x = clamped;
        clamped
    }

    /// 处理 `Event::PlaceNest(Option<i32>)`：在安全位置摆放猫窝锚点。
    pub(super) fn handle_place_nest(&mut self, x: Option<i32>) -> Vec<Effect> {
        let anchor_x = self.clamp_nest_anchor_x(x);
        self.leave_nest_gracefully();
        self.nest.placed = true;
        self.nest.anchor_x = anchor_x;
        vec![Effect::Present]
    }

    /// 处理 `Event::RemoveNest`：优雅离窝并收回桌面猫窝。
    pub(super) fn handle_remove_nest(&mut self) -> Vec<Effect> {
        self.leave_nest_gracefully();
        self.nest.placed = false;
        vec![Effect::Present]
    }

    /// 处理 `Event::NapInNest`：引导猫咪走向已摆放的猫窝并进入暖窝蜷睡态。
    pub(super) fn handle_nap_in_nest(&mut self) -> Vec<Effect> {
        if !self.nest.placed || self.nest_nap_blocked() {
            return Vec::new();
        }
        let now = self.last_mono.unwrap_or(self.last_tick);
        // 晒太阳与入窝蜷睡让步切换，避免姿态叠加冲突。
        if self.sunbath_active() {
            self.exit_env_act_safely();
        }
        self.exit_peer_skit_safely();
        self.nest.seeking = true;
        self.nest.idle_ms = 0;
        self.step_nest_approach(now)
    }

    fn enter_nest_nap(&mut self, now: MonoMs) -> Vec<Effect> {
        let mut effects = Vec::new();
        let floor = floor_y(&self.area(), &self.rect());
        let target = self.clamped(Point::new(self.nest.anchor_x, floor));
        if target != self.pos {
            self.pos = target;
            effects.push(Effect::MoveWindow { pos: self.pos });
        }
        self.nest.seeking = false;
        self.nest.occupied = true;
        self.nest.cozy_progress = self.nest.cozy_progress.max(0.25);
        self.nest.last_recovery_at = Some(now);
        self.affect.apply_impulse(AffectChannel::Joy, 0.10);
        self.current_rig = None;
        effects.push(Effect::Present);
        effects
    }

    fn step_nest_approach(&mut self, now: MonoMs) -> Vec<Effect> {
        let dx = i64::from(self.nest.anchor_x) - i64::from(self.pos.x);
        if dx.abs() <= i64::from(NEST_ARRIVE_TOLERANCE_PX) {
            return self.enter_nest_nap(now);
        }
        let dir = if dx < 0 { -1 } else { 1 };
        self.behavior.facing_left = dir < 0;
        if self.behavior.current == Behavior::Idle && self.support.is_none_or(|s| s.is_work_floor())
        {
            let _ = self.request_walk(dir, now);
        }
        vec![Effect::Present]
    }

    fn wants_auto_nest(&self) -> bool {
        let drowsy = self.stats.needs().fatigue >= NEST_AUTO_FATIGUE_THRESHOLD;
        let late_night = self.local_hour().is_some_and(|h| !(6..22).contains(&h));
        let quiet_focus = self.pomodoro.is_quiet_focus();
        drowsy || late_night || quiet_focus
    }

    /// 每拍推进桌面猫窝的归巢寻路、入窝蜷睡渐显、温和恢复与安全退场。
    pub(super) fn tick_nest(&mut self, now: MonoMs, dt_ms: u64) -> Vec<Effect> {
        if !self.nest.placed {
            return Vec::new();
        }
        if self.nest_nap_blocked() {
            if self.nest.occupied || self.nest.seeking {
                self.leave_nest_gracefully();
            }
            return Vec::new();
        }

        if self.nest.occupied {
            let dt = (dt_ms as f32 / 1000.0).min(0.25);
            let ramp = 1000.0 / NEST_COZY_RAMP_MS as f32;
            self.nest.cozy_progress = (self.nest.cozy_progress + dt * ramp).clamp(0.0, 1.0);
            let due = self
                .nest
                .last_recovery_at
                .is_none_or(|t| now.0.saturating_sub(t.0) >= NEST_RECOVERY_INTERVAL_MS);
            if due {
                self.nest.last_recovery_at = Some(now);
                self.stats.apply(Action::Stretch);
                self.affect.apply_impulse(AffectChannel::Joy, 0.05);
            }
            return Vec::new();
        }

        if self.nest.seeking {
            return self.step_nest_approach(now);
        }

        if self.wants_auto_nest()
            && self.behavior.current == Behavior::Idle
            && !self.sunbath_active()
            && self.support.is_none_or(|s| s.is_work_floor())
        {
            self.nest.idle_ms = self.nest.idle_ms.saturating_add(dt_ms);
            if self.nest.idle_ms >= NEST_AUTO_IDLE_MS {
                self.nest.seeking = true;
                self.nest.idle_ms = 0;
                return self.step_nest_approach(now);
            }
        } else {
            self.nest.idle_ms = 0;
        }
        Vec::new()
    }

    /// 供 `tick.rs` 在入窝蜷睡期间挂载 `PropKind::Nest` 舞台道具。
    pub(super) fn nest_prop_param(&self) -> Option<(PropKind, f32)> {
        if !self.nest_occupied() {
            return None;
        }
        Some((PropKind::Nest, self.nest.cozy_progress.clamp(0.0, 1.0)))
    }

    /// 供 `pose.rs` 在入窝蜷睡期间叠加温暖蜷睡姿态调制。
    pub(super) fn apply_nest_pose(&self, pose: &mut crate::pose::Pose) {
        if !self.nest_occupied() {
            return;
        }
        let cozy = self.nest.cozy_progress.clamp(0.0, 1.0);
        pose.mode = BodyMode::Lie;
        pose.prop = crate::pose::Prop::Nest;
        pose.eye_open = pose.eye_open.min((1.0 - cozy * 0.90).clamp(0.08, 1.0));
        pose.head_tilt += cozy * 3.0;
        pose.ear_l -= cozy * 2.5;
        pose.ear_r -= cozy * 2.5;
        pose.tail_lift *= 1.0 - cozy * 0.6;
    }
}
