//! 跳跃抛物线求解：重标定重力精确 `f64` 抛物线与安全时间钳制。

use crate::geom::{Point, safe_scale};

use super::foot_off_y;

/// 下落与跳跃共用的重力加速度（逻辑像素/秒²，实际步进乘 `safe_scale`）。
pub const FALL_G: f32 = 1800.0;

const JUMP_MIN_T: f64 = 0.22;
const JUMP_MAX_T: f64 = 0.85;

/// 重标定重力后的精确 `f64` 抛物线参数（物理像素与秒）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct JumpArc {
    pub p0: Point,
    pub p1: Point,
    pub apex_y: f64,
    pub t1: f64,
    pub duration: f64,
    pub vx: f64,
    pub vy0: f64,
    pub g: f64,
}

impl JumpArc {
    fn clamp_t(self, t_sec: f64) -> f64 {
        let dur = if self.duration.is_finite() && self.duration > 0.0 {
            self.duration
        } else {
            0.0
        };
        if t_sec.is_finite() {
            t_sec.clamp(0.0, dur)
        } else if t_sec.is_sign_positive() {
            dur
        } else {
            0.0
        }
    }

    /// 采样飞行 `t_sec` 秒时的脚底物理像素坐标（对负值/非有限时长与参数做安全钳制）。
    pub fn sample(self, t_sec: f64) -> (f64, f64) {
        let t = self.clamp_t(t_sec);
        let vx = if self.vx.is_finite() { self.vx } else { 0.0 };
        let vy0 = if self.vy0.is_finite() { self.vy0 } else { 0.0 };
        let g = if self.g.is_finite() { self.g } else { 0.0 };
        (
            f64::from(self.p0.x) + vx * t,
            f64::from(self.p0.y) + vy0 * t + 0.5 * g * t * t,
        )
    }

    /// 采样飞行 `t_sec` 秒时的竖直速度（物理像素/秒，向下为正）。
    pub fn vy_at(self, t_sec: f64) -> f64 {
        let t = self.clamp_t(t_sec);
        let vy0 = if self.vy0.is_finite() { self.vy0 } else { 0.0 };
        let g = if self.g.is_finite() { self.g } else { 0.0 };
        vy0 + g * t
    }
}

/// 精确保顶点钳制时长抛物线求解（全程 `f64`）：保证 `y(t1) == apex_y >= min_apex_y` 且 `y(T) == p1.y`。
pub fn solve_parabola(p0: Point, p1: Point, area_y: i32, scale: f32) -> Option<JumpArc> {
    let s = f64::from(safe_scale(scale));
    let p0x = f64::from(p0.x);
    let p0y = f64::from(p0.y);
    let p1x = f64::from(p1.x);
    let p1y = f64::from(p1.y);
    let apex_margin = (24.0 + 0.12 * (p1x - p0x).abs() / s).clamp(24.0, 56.0) * s;
    let min_apex_y = f64::from(area_y.saturating_add(foot_off_y(scale)));
    let apex_y = (p0y.min(p1y) - apex_margin).max(min_apex_y);
    let h1 = p0y - apex_y;
    let h2 = p1y - apex_y;
    if p1y <= p0y {
        if !(h1 > 0.0 && h2 > 0.0) {
            return None;
        }
    } else if !(h1 >= 0.0 && h2 >= 0.0 && h1 + h2 > 0.0) {
        return None;
    }
    let g0 = f64::from(FALL_G) * s;
    let sh1 = h1.sqrt();
    let sh2 = h2.sqrt();
    let t_raw = (2.0 * h1 / g0).sqrt() + (2.0 * h2 / g0).sqrt();
    if !t_raw.is_finite() || t_raw <= 0.0 {
        return None;
    }
    let duration = t_raw.clamp(JUMP_MIN_T, JUMP_MAX_T);
    let r = t_raw / duration;
    let g = g0 * r * r;
    let t1 = if h1 == 0.0 {
        0.0
    } else {
        duration * sh1 / (sh1 + sh2)
    };
    let vy0 = -g * t1;
    let vx = (p1x - p0x) / duration;
    if !vx.is_finite() || !vy0.is_finite() || !g.is_finite() {
        return None;
    }
    Some(JumpArc {
        p0,
        p1,
        apex_y,
        t1,
        duration,
        vx,
        vy0,
        g,
    })
}
