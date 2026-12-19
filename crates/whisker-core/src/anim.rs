//! 动画状态：呼吸、眨眼时间表、视线与朝向。走动、追逐这类动作在 behavior.rs，这里只管与行为无关的那一层。

use std::f32::consts::TAU;

use crate::{geom::Point, pose::Pose, time::MonoMs};

/// 呼吸一个周期的毫秒数。
const BREATH_PERIOD_MS: f32 = 3200.0;
/// 一次眨眼的毫秒数。
const BLINK_MS: u64 = 140;
/// 两次眨眼之间的间隔范围。
const BLINK_GAP_MIN_MS: u64 = 2500;
const BLINK_GAP_EXTRA_MS: u64 = 3500;
/// `face_cursor` 兼容接口的迟滞带像素。
const TURN_PX: f32 = 40.0;
/// 光标进入猫周围这么近（逻辑像素）才算潜在互动，远离时只动眼睛不转身。
pub const INTERACT_RANGE: f32 = 220.0;
/// 光标需在近处持续停留这么久（毫秒）才判定用户想互动（转身/追逐共用）。
pub const INTERACT_DWELL_MS: u64 = 1200;
/// 光标越过身体对称中心这么远（逻辑像素）才开始累计转身停留。
const TURN_GATE_PX: f32 = 36.0;
/// 一次转身后的冷却时间（毫秒），防止光标来回晃动导致反复翻身。
const TURN_COOLDOWN_MS: u64 = 1500;
/// 单拍累计/衰减的最大步长（毫秒），避免暂停后跳帧瞬间触发转身。
const FACING_DT_CAP_MS: u64 = 250;
/// 视线归一化的距离，超过这么远就盯到头。
const GAZE_RANGE_X: f32 = 260.0;
const GAZE_RANGE_Y: f32 = 200.0;

#[derive(Debug, Clone)]
pub struct Anim {
    rng: u64,
    blink_started: Option<MonoMs>,
    next_blink: MonoMs,
    /// 视线方向，各分量 -1 到 1。屏幕坐标语义，向右、向下为正。
    gaze: (f32, f32),
    facing_left: bool,
    /// 光标停留在另一侧近处的累计毫秒数。
    turn_dwell_ms: u64,
    /// 距离下一次允许因光标转身还剩多少毫秒。
    turn_cooldown_ms: u64,
}

impl Anim {
    /// `seed` 决定眨眼节奏，每个实例各不相同。
    pub fn new(seed: u64) -> Anim {
        let mut anim = Anim {
            rng: seed | 1,
            blink_started: None,
            next_blink: MonoMs(0),
            gaze: (0.0, 0.0),
            facing_left: false,
            turn_dwell_ms: 0,
            turn_cooldown_ms: 0,
        };
        anim.next_blink = MonoMs(1200 + anim.next_rand() % BLINK_GAP_EXTRA_MS);
        anim
    }

    pub fn is_blinking(&self) -> bool {
        self.blink_started.is_some()
    }

    /// 是否朝左。朝左时猫整体镜像，头部在窗口里的位置也跟着翻。
    pub fn facing_left(&self) -> bool {
        self.facing_left
    }

    /// 行为层带着方向走动或追鼠标时由它定朝向。停下之后转身迟滞从这个方向接着算，
    /// 不会因为光标在另一侧就一拍翻回去。
    pub fn face(&mut self, left: bool) {
        if left != self.facing_left {
            self.facing_left = left;
            self.turn_cooldown_ms = TURN_COOLDOWN_MS;
        }
        self.turn_dwell_ms = 0;
    }

    /// 推进到 `now`。呼吸由时间直接算，这里只管眨眼的时间表。
    pub fn advance(&mut self, now: MonoMs) {
        match self.blink_started {
            Some(start) if now.0.saturating_sub(start.0) >= BLINK_MS => {
                self.blink_started = None;
                self.next_blink = MonoMs(
                    now.0
                        .saturating_add(BLINK_GAP_MIN_MS + self.next_rand() % BLINK_GAP_EXTRA_MS),
                );
            }
            None if now >= self.next_blink => self.blink_started = Some(now),
            _ => {}
        }
    }

    /// 这一刻的姿态。
    pub fn pose(&self, now: MonoMs) -> Pose {
        let phase = (now.0 as f32 % BREATH_PERIOD_MS) / BREATH_PERIOD_MS * TAU;
        Pose {
            body_dy: phase.sin() * 1.2,
            head_dy: phase.sin() * 0.7,
            eye_open: self.eye_open(now),
            gaze_x: self.gaze.0,
            gaze_y: self.gaze.1,
            flip: self.facing_left,
            ..Pose::default()
        }
    }

    fn eye_open(&self, now: MonoMs) -> f32 {
        let Some(start) = self.blink_started else {
            return 1.0;
        };
        let t = now.0.saturating_sub(start.0) as f32 / BLINK_MS as f32;
        // 三角波：睁开、闭上、睁开。
        (2.0 * t.min(1.0) - 1.0).abs()
    }

    /// 看向光标。`anchor` 是头部中心在屏幕上的位置。
    pub fn watch(&mut self, cursor: Point, anchor: Point) {
        let dx = cursor.x as f32 - anchor.x as f32;
        let dy = cursor.y as f32 - anchor.y as f32;
        self.gaze = (
            (dx / GAZE_RANGE_X).clamp(-1.0, 1.0),
            (dy / GAZE_RANGE_Y).clamp(-1.0, 1.0),
        );
        self.face_cursor(cursor, anchor);
    }

    /// 只按光标位置更新身体朝向，保留迟滞带，不动视线。眼睛由 `Gaze` 管，身子少转。
    pub fn face_cursor(&mut self, cursor: Point, anchor: Point) {
        let dx = cursor.x as f32 - anchor.x as f32;
        if dx < -TURN_PX {
            self.facing_left = true;
        } else if dx > TURN_PX {
            self.facing_left = false;
        }
    }

    /// 按距离、停留阈值与冷却时间更新身体朝向。
    /// `anchor` 应使用不随朝向跳变的对称中心点（窗口中心 x 与头部 y），`scale` 为 DPI 缩放。
    pub fn update_facing(&mut self, cursor: Point, anchor: Point, scale: f32, dt_ms: u64) {
        let dt_ms = dt_ms.min(FACING_DT_CAP_MS);
        let scale = crate::geom::safe_scale(scale);
        self.turn_cooldown_ms = self.turn_cooldown_ms.saturating_sub(dt_ms);
        let dx = cursor.x as f32 - anchor.x as f32;
        let dy = cursor.y as f32 - anchor.y as f32;
        let dist = dx.hypot(dy);
        if !dist.is_finite() || dist > INTERACT_RANGE * scale {
            // 离开互动区后 3 倍速衰减：偶发路过不会攒满，短暂抖出边界也不会立刻清零。
            self.turn_dwell_ms = self.turn_dwell_ms.saturating_sub(dt_ms.saturating_mul(3));
            return;
        }
        if self.turn_cooldown_ms > 0 {
            self.turn_dwell_ms = 0;
            return;
        }
        let gate = TURN_GATE_PX * scale;
        let want_left = if dx < -gate {
            Some(true)
        } else if dx > gate {
            Some(false)
        } else {
            None
        };
        let Some(want_left) = want_left else {
            self.turn_dwell_ms = 0;
            return;
        };
        if want_left == self.facing_left {
            self.turn_dwell_ms = 0;
            return;
        }
        self.turn_dwell_ms = self.turn_dwell_ms.saturating_add(dt_ms);
        if self.turn_dwell_ms >= INTERACT_DWELL_MS {
            self.facing_left = want_left;
            self.turn_dwell_ms = 0;
            self.turn_cooldown_ms = TURN_COOLDOWN_MS;
        }
    }

    /// 暂停光标转身累计（拖拽、舔毛、捂眼、行走或无输入时），同时照常走完冷却。
    pub fn pause_facing(&mut self, dt_ms: u64) {
        self.turn_cooldown_ms = self
            .turn_cooldown_ms
            .saturating_sub(dt_ms.min(FACING_DT_CAP_MS));
        self.turn_dwell_ms = 0;
    }

    /// 直接写入这一帧的视线方向，各分量夹在 -1 到 1。
    pub fn set_gaze(&mut self, gaze: (f32, f32)) {
        let clamp = |v: f32| {
            if v.is_finite() {
                v.clamp(-1.0, 1.0)
            } else {
                0.0
            }
        };
        self.gaze = (clamp(gaze.0), clamp(gaze.1));
    }

    /// xorshift64，够给眨眼间隔打散用。
    fn next_rand(&mut self) -> u64 {
        crate::xorshift64(&mut self.rng)
    }
}

#[cfg(test)]
mod tests;
