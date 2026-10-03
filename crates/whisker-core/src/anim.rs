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
/// 光标越过头部中心这么多像素才转身，防止在中心附近来回抖。
const TURN_PX: f32 = 40.0;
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
        self.facing_left = left;
    }

    /// 推进到 `now`。呼吸由时间直接算，这里只管眨眼的时间表。
    pub fn advance(&mut self, now: MonoMs) {
        match self.blink_started {
            Some(start) if now.0.saturating_sub(start.0) >= BLINK_MS => {
                self.blink_started = None;
                self.next_blink =
                    MonoMs(now.0 + BLINK_GAP_MIN_MS + self.next_rand() % BLINK_GAP_EXTRA_MS);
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

    /// 直接写入这一帧的视线方向，各分量夹在 -1 到 1。
    pub fn set_gaze(&mut self, gaze: (f32, f32)) {
        self.gaze = (gaze.0.clamp(-1.0, 1.0), gaze.1.clamp(-1.0, 1.0));
    }

    /// xorshift64，够给眨眼间隔打散用。
    fn next_rand(&mut self) -> u64 {
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.rng = x;
        x
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blink_opens_closes_opens() {
        let mut a = Anim::new(7);
        let start = a.next_blink;
        a.advance(MonoMs(start.0 - 1));
        assert!(!a.is_blinking());
        a.advance(start);
        assert!(a.is_blinking());
        assert_eq!(a.pose(start).eye_open, 1.0);
        assert!(a.pose(MonoMs(start.0 + 70)).eye_open < 0.05);
        a.advance(MonoMs(start.0 + BLINK_MS));
        assert!(!a.is_blinking());
        assert!(a.next_blink.0 >= start.0 + BLINK_MS + BLINK_GAP_MIN_MS);
    }

    #[test]
    fn breathing_is_small_and_periodic() {
        let a = Anim::new(1);
        let t0 = a.pose(MonoMs(0)).body_dy;
        let t80 = a.pose(MonoMs(800)).body_dy;
        assert!(t80 > t0 && t80 <= 1.21);
        assert!((a.pose(MonoMs(3200)).body_dy - t0).abs() < 0.01);
    }

    #[test]
    fn facing_has_hysteresis() {
        let mut a = Anim::new(3);
        let anchor = Point::new(500, 500);
        a.watch(Point::new(400, 500), anchor);
        assert!(a.pose(MonoMs(0)).flip);
        a.watch(Point::new(520, 500), anchor);
        assert!(a.pose(MonoMs(0)).flip, "还在迟滞带里，不该转身");
        a.watch(Point::new(560, 500), anchor);
        assert!(!a.pose(MonoMs(0)).flip);
    }

    #[test]
    fn gaze_is_clamped() {
        let mut a = Anim::new(3);
        a.watch(Point::new(5000, -5000), Point::new(0, 0));
        let p = a.pose(MonoMs(0));
        assert_eq!((p.gaze_x, p.gaze_y), (1.0, -1.0));
    }
}
