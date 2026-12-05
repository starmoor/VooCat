//! 可复用晕眩反应状态机与近距光标绕头转圈检测（供 `ID-29` 与后续剧烈甩动反应共用）。
//! 子模块导航：绕头与甩动检测器见 `dizzy/trackers.rs`，回归单测见 `dizzy_tests.rs`。

use crate::{
    geom::{Point, safe_scale},
    mind::FlavorReason,
    pose::{BodyMode, Pose},
    time::MonoMs,
};

use super::{
    Behavior, BehaviorState, Context,
    geom::smoothstep,
    spec::{AmbientPolicy, GazeOverride},
    state::{ActionPayload, SpeechCue, WalkPurpose},
};

mod trackers;
use trackers::{ORBIT_COOLDOWN_MS, OrbitTracker, ShakeTracker};

/// 晕眩反应的默认持续时长（毫秒）。
pub const DIZZY_DEFAULT_MS: u64 = 2400;
/// 晕眩最短有效时长（毫秒），避免外部触发传入 0 导致无意义闪烁。
const DIZZY_MIN_MS: u64 = 240;
/// 晕眩强度的淡入与淡出时长（毫秒）。
const DIZZY_ATTACK_MS: u64 = 180;
const DIZZY_RELEASE_MS: u64 = 560;
/// 晕眩相位角速度（弧度/秒）。
const DIZZY_PHASE_SPEED: f32 = 5.2;

const DIZZY_CUE: SpeechCue = SpeechCue {
    reason: FlavorReason::Dizzy,
    chance: 0.35,
    cooldown_ms: 90_000,
};

#[derive(Debug, Clone, Copy)]
struct ActiveDizzy {
    elapsed_ms: u64,
    duration_ms: u64,
    dir: f32,
}

impl ActiveDizzy {
    fn intensity(self) -> f32 {
        if self.elapsed_ms >= self.duration_ms || self.duration_ms == 0 {
            return 0.0;
        }
        let half = (self.duration_ms / 2).max(1);
        let attack = DIZZY_ATTACK_MS.min(half) as f32;
        let release = DIZZY_RELEASE_MS.min(half) as f32;
        let in_w = smoothstep(self.elapsed_ms as f32 / attack);
        let rem = self.duration_ms.saturating_sub(self.elapsed_ms) as f32;
        let out_w = smoothstep(rem / release);
        in_w.min(out_w)
    }

    fn phase(self) -> f32 {
        (self.elapsed_ms as f32 / 1000.0) * DIZZY_PHASE_SPEED * self.dir
    }
}

/// 晕眩状态：集中管理活跃包络、相位、近距绕头检测器与拖拽甩动检测器。
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct DizzyState {
    active: Option<ActiveDizzy>,
    orbit: OrbitTracker,
    shake: ShakeTracker,
    cooldown_until: Option<MonoMs>,
}

impl DizzyState {
    pub(super) fn new() -> Self {
        Self::default()
    }

    pub(super) fn is_active(&self) -> bool {
        self.active.is_some()
    }

    pub(super) fn reset_orbit(&mut self) {
        self.orbit.reset();
    }

    pub(super) fn reset_shake(&mut self) {
        self.shake.reset();
    }

    pub(super) fn shake_intensity(&self) -> f32 {
        self.shake.intensity()
    }

    /// 清除当前晕眩、绕圈与甩动累计，保留冷却水位以防隐私切出后立刻反复触发。
    pub(super) fn clear(&mut self) {
        self.active = None;
        self.orbit.reset();
        self.shake.reset();
    }

    pub(super) fn trigger(&mut self, now: MonoMs, duration_ms: u64, dir: f32) {
        let sign = if dir.is_finite() && dir < 0.0 {
            -1.0
        } else {
            1.0
        };
        let dur = duration_ms.max(DIZZY_MIN_MS);
        self.active = Some(ActiveDizzy {
            elapsed_ms: 0,
            duration_ms: dur,
            dir: sign,
        });
        self.orbit.reset();
        self.shake.reset();
        self.cooldown_until = Some(MonoMs(
            now.0.saturating_add(dur).saturating_add(ORBIT_COOLDOWN_MS),
        ));
    }

    pub(super) fn on_cooldown(&self, now: MonoMs) -> bool {
        self.cooldown_until.is_some_and(|until| now < until)
    }

    fn advance_active(&mut self, dt_ms: u64) {
        if let Some(mut active) = self.active {
            active.elapsed_ms = active.elapsed_ms.saturating_add(dt_ms);
            if active.elapsed_ms >= active.duration_ms {
                self.active = None;
            } else {
                self.active = Some(active);
            }
        }
    }

    pub(super) fn gaze_override(&self) -> Option<GazeOverride> {
        let active = self.active?;
        let w = active.intensity();
        if w <= 0.05 {
            return None;
        }
        let p = active.phase();
        Some(GazeOverride::Fixed(p.cos() * 0.42 * w, p.sin() * 0.28 * w))
    }

    pub(super) fn apply_pose(&self, pose: &mut Pose, grounded: bool) {
        let Some(active) = self.active else {
            return;
        };
        if pose.cover_eyes > 0.1 {
            return;
        }
        apply_dizzy_curve(pose, active.intensity(), active.phase(), grounded);
    }
}

fn apply_dizzy_curve(pose: &mut Pose, w: f32, phase: f32, grounded: bool) {
    if w <= 0.001 {
        return;
    }
    let sway = phase * 0.72;
    let s = sway.sin();
    let c = sway.cos();
    pose.head_tilt += s * 8.5 * w;
    pose.head_dx += c * 2.1 * w;
    // 略微低头、双耳向外垂成“飞机耳”并带轻微惯性滞后：贴合真实猫咪晃神感，也确保坐姿下在 192×192 内不触顶裁切。
    pose.head_dy += (3.8 + (sway * 2.0).sin() * 0.9) * w;
    pose.ear_l += (-19.0 + c * 3.0) * w;
    pose.ear_r += (19.0 + c * 3.0) * w;
    if grounded {
        pose.body_tilt += (sway - 0.5).sin() * 2.4 * w;
        pose.body_squash += (0.96 - pose.body_squash) * (0.5 * w);
    }
    let target_open = 1.0 - 0.20 * w;
    pose.eye_open = pose.eye_open.min(target_open);
    pose.blush = pose.blush.max(0.68 * w);
    pose.dizzy = w;
    pose.dizzy_phase = phase;
}

/// 供 `voocat render --pose dizzy` 使用的无状态晕眩姿态采样（直接复用内核曲线）。
pub fn sample_preview_dizzy(t_sec: f32) -> Pose {
    let t = if t_sec.is_finite() {
        t_sec.max(0.0)
    } else {
        0.0
    };
    let active = ActiveDizzy {
        elapsed_ms: (t * 1000.0).round() as u64,
        duration_ms: DIZZY_DEFAULT_MS,
        dir: 1.0,
    };
    let mut pose = Pose {
        mode: BodyMode::Sit,
        ..Pose::default()
    };
    apply_dizzy_curve(&mut pose, active.intensity(), active.phase(), true);
    pose.sanitized()
}

impl BehaviorState {
    /// 当前是否处于晕眩反应中。
    pub fn is_dizzy(&self) -> bool {
        self.dizzy.is_active()
    }

    /// 被拎起拖拽时的当前剧烈甩动强度（`0.0..=1.0`，非 `Held` 恒为 `0.0`）。
    pub fn drag_shake_intensity(&self) -> f32 {
        if self.current == Behavior::Held {
            self.dizzy.shake_intensity()
        } else {
            0.0
        }
    }

    /// 喂入拖拽窗口平滑加速度（逻辑 px/s²）；持续剧烈甩动越过阈值时触发共享晕眩并返回 `true`。
    pub fn step_drag_shake(&mut self, now: MonoMs, dt_ms: u64, accel: [f32; 2]) -> bool {
        if self.current != Behavior::Held || self.dizzy.is_active() || self.dizzy.on_cooldown(now) {
            self.dizzy.reset_shake();
            return false;
        }
        if let Some(dir) = self.dizzy.shake.step(accel, dt_ms) {
            if let ActionPayload::Held { struggled } = &mut self.runner.active.payload {
                *struggled = true;
            }
            self.trigger_dizzy(now, DIZZY_DEFAULT_MS, dir);
            return true;
        }
        false
    }

    /// 显式触发一次晕眩反应（与 `ID-29` 光标绕圈共享同一状态，供后续剧烈甩动反应直接复用）。
    /// 与 `enter.rs` 切入 `Sleep | Jump | Peek` 时自动清理的口径保持对称，上述三态下直接忽略。
    pub fn trigger_dizzy(&mut self, now: MonoMs, duration_ms: u64, dir: f32) {
        if matches!(
            self.current,
            Behavior::Sleep | Behavior::Jump | Behavior::Peek
        ) {
            return;
        }
        self.dizzy.trigger(now, duration_ms, dir);
        self.interest = 0.0;
        self.near_cursor_ms = 0;
        self.micros.clear();
        self.pending_flavor = Some((self.current, DIZZY_CUE));
    }

    /// 同步 `World` 最新轮询光标（优先于 `perception.cursor`，与 `World::tick` 口径一致）。
    pub(crate) fn set_live_cursor(&mut self, cursor: Option<Point>) {
        self.live_cursor = cursor;
    }

    /// 清除当前晕眩与绕圈累计（用于隐私捂眼期间的兜底清理）。
    pub(crate) fn clear_dizzy(&mut self) {
        self.dizzy.clear();
    }

    fn allows_cursor_orbit(&self) -> bool {
        match self.current {
            Behavior::Idle | Behavior::Watch | Behavior::ChaseCursor => true,
            Behavior::Walk => matches!(
                self.runner.active.payload,
                ActionPayload::Walk {
                    purpose: WalkPurpose::Wander,
                    ..
                }
            ),
            _ => false,
        }
    }

    /// 推进晕眩计时与近距绕头转圈检测；命中阈值时平稳切回 `Idle` 并挂入可选 `dizzy` 风味台词。
    pub(super) fn tick_dizzy(
        &mut self,
        now: MonoMs,
        dt_clamped: u64,
        ctx: &Context,
        policy: AmbientPolicy,
    ) {
        self.dizzy.advance_active(dt_clamped);
        let eligible = policy != AmbientPolicy::Quiet
            && !ctx.do_not_disturb
            && ctx.perception.input_available
            && self.allows_cursor_orbit();
        if !eligible {
            self.dizzy.reset_orbit();
            return;
        }
        if self.dizzy.is_active() || self.dizzy.on_cooldown(now) {
            self.dizzy.reset_orbit();
            return;
        }
        let cursor = self.live_cursor.or(ctx.perception.cursor);
        let anchor = self.head_center(now, ctx);
        let scale = safe_scale(ctx.scale);
        if let Some(dir) = self.dizzy.orbit.step(cursor, anchor, scale, dt_clamped) {
            if self.current != Behavior::Idle {
                self.runner.plan.clear();
                self.enter_idle(now);
            }
            self.trigger_dizzy(now, DIZZY_DEFAULT_MS, dir);
        }
    }
}

#[cfg(test)]
#[path = "dizzy_tests.rs"]
mod tests;
