//! 可复用晕眩反应状态机与近距光标绕头转圈检测（供 `ID-29` 与后续剧烈甩动反应共用）。

use std::f32::consts::{PI, TAU};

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

/// 晕眩反应的默认持续时长（毫秒）。
pub const DIZZY_DEFAULT_MS: u64 = 2400;
/// 晕眩最短有效时长（毫秒），避免外部触发传入 0 导致无意义闪烁。
const DIZZY_MIN_MS: u64 = 240;
/// 晕眩强度的淡入与淡出时长（毫秒）。
const DIZZY_ATTACK_MS: u64 = 180;
const DIZZY_RELEASE_MS: u64 = 560;
/// 晕眩相位角速度（弧度/秒）。
const DIZZY_PHASE_SPEED: f32 = 5.2;

/// 绕头检测的内外环形半径（逻辑像素）：避开正中 `±π` 跳变并忽略远端光标。
const ORBIT_MIN_RADIUS: f32 = 14.0;
const ORBIT_MAX_RADIUS: f32 = 180.0;
/// 头部锚点单拍位移超过该逻辑像素（如转身或瞬移）时，刷新参考角而不累计伪角增量。
const ORBIT_ANCHOR_JUMP_PX: f32 = 18.0;
/// 单拍允许累计的最大角位移（弧度），过滤瞬移跨头。
const ORBIT_MAX_STEP_RAD: f32 = 2.4;
/// 视为“仍在绕圈”的最小单拍角位移（弧度）。
const ORBIT_MIN_STEP_RAD: f32 = 0.015;
/// 停顿超过该时长（毫秒）后切换为快速衰减，防止零散移动慢慢攒满。
const ORBIT_STILL_GRACE_MS: u64 = 280;
/// 活跃绕圈、停顿与离环时的指数衰减速率（1/秒）。
const ORBIT_DECAY_ACTIVE: f32 = 0.22;
const ORBIT_DECAY_IDLE: f32 = 2.6;
const ORBIT_DECAY_INNER: f32 = 1.2;
const ORBIT_DECAY_FAR: f32 = 3.0;
/// 触发晕眩所需的同向累计角位移（约 1.85 整圈，弧度）。
const ORBIT_THRESHOLD_RAD: f32 = 1.85 * TAU;
/// 光标绕圈与剧烈甩动共享的冷却时长（毫秒）。
const ORBIT_COOLDOWN_MS: u64 = 12_000;

/// 拖拽剧烈甩动加速度阈值（逻辑 px/s²）：温和拖动通常 < 220，快速来回晃动滤波后可达 500–1200。
const SHAKE_ACCEL_THRESHOLD: f32 = 300.0;
/// 来回甩动过零折返期间的停顿宽限时长（毫秒），避免每次过零瞬间清空累计能量。
const SHAKE_STILL_GRACE_MS: u64 = 240;
/// 剧烈甩动累计能量时的缓慢衰减速率与停手后的快速衰减速率（1/秒）。
const SHAKE_DECAY_ACTIVE: f32 = 0.35;
const SHAKE_DECAY_IDLE: f32 = 3.2;
/// 高加速度反向折返甩动时的单次折返能量脉冲（区分来回甩动与单向长距离拖动）。
const SHAKE_REVERSAL_IMPULSE: f32 = 0.08;
/// 触发晕眩的归一化甩动能量阈值。
const SHAKE_TRIGGER_ENERGY: f32 = 1.0;

const DIZZY_CUE: SpeechCue = SpeechCue {
    reason: FlavorReason::Dizzy,
    chance: 0.35,
    cooldown_ms: 90_000,
};

#[derive(Debug, Clone, Copy, Default)]
struct OrbitTracker {
    accum_rad: f32,
    last_angle: Option<f32>,
    last_anchor: Option<Point>,
    still_ms: u64,
}

impl OrbitTracker {
    fn reset(&mut self) {
        *self = Self::default();
    }

    fn decay(&mut self, rate: f32, dt_s: f32) {
        if self.accum_rad == 0.0 || dt_s <= 0.0 {
            return;
        }
        self.accum_rad *= (-rate * dt_s).exp();
        if self.accum_rad.abs() < 1e-4 || !self.accum_rad.is_finite() {
            self.accum_rad = 0.0;
        }
    }

    /// 喂入一拍光标与头部锚点（物理像素），达到同向累计阈值时返回旋转方向（`+1.0` / `-1.0`）。
    fn step(
        &mut self,
        cursor: Option<Point>,
        anchor: Point,
        scale: f32,
        dt_ms: u64,
    ) -> Option<f32> {
        if dt_ms == 0 {
            return None;
        }
        let dt_s = dt_ms as f32 / 1000.0;
        let Some(cursor) = cursor else {
            self.last_angle = None;
            self.last_anchor = None;
            self.still_ms = self.still_ms.saturating_add(dt_ms);
            self.decay(ORBIT_DECAY_IDLE, dt_s);
            return None;
        };
        let dx = (i64::from(cursor.x) - i64::from(anchor.x)) as f32;
        let dy = (i64::from(cursor.y) - i64::from(anchor.y)) as f32;
        let dist = dx.hypot(dy);
        let r_min = ORBIT_MIN_RADIUS * scale;
        let r_max = ORBIT_MAX_RADIUS * scale;
        if !dist.is_finite() || dist < r_min || dist > r_max {
            self.last_angle = None;
            self.last_anchor = None;
            self.still_ms = self.still_ms.saturating_add(dt_ms);
            let rate = if dist < r_min {
                ORBIT_DECAY_INNER
            } else {
                ORBIT_DECAY_FAR
            };
            self.decay(rate, dt_s);
            return None;
        }
        let angle = dy.atan2(dx);
        let anchor_jumped = self.last_anchor.is_some_and(|prev| {
            let adx = (i64::from(anchor.x) - i64::from(prev.x)) as f32;
            let ady = (i64::from(anchor.y) - i64::from(prev.y)) as f32;
            adx.hypot(ady) > ORBIT_ANCHOR_JUMP_PX * scale
        });
        if !anchor_jumped && let Some(prev) = self.last_angle {
            let delta = wrap_pi(angle - prev);
            if delta.is_finite() && delta.abs() <= ORBIT_MAX_STEP_RAD {
                if delta.abs() > ORBIT_MIN_STEP_RAD {
                    self.accum_rad += delta;
                    self.still_ms = 0;
                } else {
                    self.still_ms = self.still_ms.saturating_add(dt_ms);
                }
            } else {
                self.still_ms = self.still_ms.saturating_add(dt_ms);
            }
        }
        self.last_angle = Some(angle);
        self.last_anchor = Some(anchor);
        let rate = if self.still_ms >= ORBIT_STILL_GRACE_MS {
            ORBIT_DECAY_IDLE
        } else {
            ORBIT_DECAY_ACTIVE
        };
        self.decay(rate, dt_s);
        if self.accum_rad.abs() >= ORBIT_THRESHOLD_RAD {
            let dir = if self.accum_rad >= 0.0 { 1.0 } else { -1.0 };
            self.reset();
            Some(dir)
        } else {
            None
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct ShakeTracker {
    energy: f32,
    last_sign: f32,
    still_ms: u64,
}

impl ShakeTracker {
    fn reset(&mut self) {
        *self = Self::default();
    }

    fn intensity(&self) -> f32 {
        self.energy.clamp(0.0, 1.0)
    }

    /// 喂入一拍拖拽平滑加速度（逻辑 px/s²），能量越过阈值时返回甩动方向符号（`+1.0` / `-1.0`）。
    fn step(&mut self, accel: [f32; 2], dt_ms: u64) -> Option<f32> {
        if dt_ms == 0 {
            return None;
        }
        let dt_s = (dt_ms.min(250) as f32) / 1000.0;
        if !accel[0].is_finite() || !accel[1].is_finite() {
            self.still_ms = self.still_ms.saturating_add(dt_ms);
            self.decay(dt_s);
            return None;
        }
        let mag = accel[0].hypot(accel[1]);
        if !mag.is_finite() || mag <= SHAKE_ACCEL_THRESHOLD {
            self.still_ms = self.still_ms.saturating_add(dt_ms);
            self.decay(dt_s);
            return None;
        }
        let sign = if accel[0].abs() >= accel[1].abs() {
            if accel[0] < 0.0 { -1.0 } else { 1.0 }
        } else if accel[1] < 0.0 {
            -1.0
        } else {
            1.0
        };
        let reversal_bump = if self.last_sign != 0.0 && sign != self.last_sign {
            SHAKE_REVERSAL_IMPULSE
        } else {
            0.0
        };
        self.last_sign = sign;
        self.still_ms = 0;
        let excess = ((mag - SHAKE_ACCEL_THRESHOLD) / 280.0).min(2.6);
        self.energy =
            (self.energy * (-SHAKE_DECAY_ACTIVE * dt_s).exp() + excess * dt_s + reversal_bump)
                .clamp(0.0, 1.25);
        if self.energy >= SHAKE_TRIGGER_ENERGY {
            self.reset();
            Some(if accel[0].abs() > 1.0 {
                if accel[0] < 0.0 { -1.0 } else { 1.0 }
            } else {
                sign
            })
        } else {
            None
        }
    }

    fn decay(&mut self, dt_s: f32) {
        if self.energy == 0.0 || dt_s <= 0.0 {
            return;
        }
        let rate = if self.still_ms >= SHAKE_STILL_GRACE_MS {
            SHAKE_DECAY_IDLE
        } else {
            SHAKE_DECAY_ACTIVE
        };
        self.energy *= (-rate * dt_s).exp();
        if self.energy < 1e-4 || !self.energy.is_finite() {
            self.reset();
        }
    }
}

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

/// 将任意弧度折叠到 `(-PI, PI]`。
fn wrap_pi(mut rad: f32) -> f32 {
    if !rad.is_finite() {
        return 0.0;
    }
    while rad > PI {
        rad -= TAU;
    }
    while rad <= -PI {
        rad += TAU;
    }
    rad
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
