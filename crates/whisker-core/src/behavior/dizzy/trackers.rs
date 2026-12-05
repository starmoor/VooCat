//! 晕眩触发检测器：近距光标绕头转圈累积与拖拽剧烈甩动能量追踪。

use std::f32::consts::{PI, TAU};

use crate::geom::Point;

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
pub(super) const ORBIT_COOLDOWN_MS: u64 = 12_000;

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

#[derive(Debug, Clone, Copy, Default)]
pub(super) struct OrbitTracker {
    accum_rad: f32,
    last_angle: Option<f32>,
    last_anchor: Option<Point>,
    still_ms: u64,
}

impl OrbitTracker {
    pub(super) fn reset(&mut self) {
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
    pub(super) fn step(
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
pub(super) struct ShakeTracker {
    energy: f32,
    last_sign: f32,
    still_ms: u64,
}

impl ShakeTracker {
    pub(super) fn reset(&mut self) {
        *self = Self::default();
    }

    pub(super) fn intensity(&self) -> f32 {
        self.energy.clamp(0.0, 1.0)
    }

    /// 喂入一拍拖拽平滑加速度（逻辑 px/s²），能量越过阈值时返回甩动方向符号（`+1.0` / `-1.0`）。
    pub(super) fn step(&mut self, accel: [f32; 2], dt_ms: u64) -> Option<f32> {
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
