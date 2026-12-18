//! 第二幕惊逃的运动子阶段定义、抛物线重力积分与姿态只读采样视图。
//! 子模块导航：运动子阶段推进 `step`。

mod step;

use crate::{geom::Point, terrain::FALL_G};

use super::{FleeCtx, FleeState, FleeTick};

/// 起跑/起跳前的蓄力时长，毫秒（杜绝静止一帧瞬发）。
pub(super) const CROUCH_SPRINT_MS: u64 = 110;
pub(super) const CROUCH_HOP_MS: u64 = 90;
/// 落地压扁缓冲与余速轻滑时长，毫秒。
const LAND_MS: u64 = 120;
/// 急刹滑停时长下限与上限，毫秒。
const SKID_MIN_MS: u64 = 150;
const SKID_MAX_MS: u64 = 200;

/// 贴地奔跑加速度与限速（逻辑像素/秒²、逻辑像素/秒）。
const SPRINT_ACCEL_LOGICAL: f32 = 2000.0;
const SPRINT_START_VX_LOGICAL: f32 = 150.0;
pub(super) const SPRINT_MAX_VX_FRESH: f32 = 580.0;
pub(super) const SPRINT_MAX_VX_TIRED: f32 = 280.0;
/// 急刹高摩擦减速度（逻辑像素/秒²）。
const SKID_DECEL_LOGICAL: f32 = 3200.0;
/// 躲避抛物线水平初速度上限（逻辑像素/秒），严禁拿距离硬除滞空时间反算超音速。
pub(super) const MAX_HOP_VX_FRESH: f32 = 560.0;
pub(super) const MAX_HOP_VX_TIRED: f32 = 300.0;
const MAX_FALL_VY: f32 = 1400.0;

#[derive(Debug, Clone, Copy)]
pub(super) struct Hop {
    pub(super) x: f32,
    pub(super) y: f32,
    pub(super) vx: f32,
    vy: f32,
    vy0: f32,
    floor_y: i32,
    arc_px: f32,
}

impl Hop {
    /// 以限速水平初速 `vx` 与克制弧高 `arc_px` 发射真实抛物线（不反算超音速）。
    fn launch_clamped(start: Point, vx: f32, arc_px: f32, floor_y: i32, scale: f32) -> Self {
        let g = FALL_G * scale;
        let clamped_arc = arc_px.max(24.0 * scale);
        let vy0 = -(2.0 * g * clamped_arc).sqrt().min(MAX_FALL_VY * scale);
        let max_vx = MAX_HOP_VX_FRESH * scale;
        Self {
            x: start.x as f32,
            y: start.y as f32,
            vx: vx.clamp(-max_vx, max_vx),
            vy: vy0,
            vy0,
            floor_y,
            arc_px: clamped_arc,
        }
    }

    fn step(
        &mut self,
        dt: u64,
        min_x: i32,
        max_x: i32,
        min_y: i32,
        floor_y: i32,
        scale: f32,
    ) -> (Point, bool) {
        self.floor_y = floor_y;
        let phys_dt = (dt as f32 / 1000.0).min(0.25);
        let g = FALL_G * scale;
        self.vy = (self.vy + g * phys_dt).clamp(-MAX_FALL_VY * scale, MAX_FALL_VY * scale);
        let next_x = (self.x + self.vx * phys_dt).clamp(min_x as f32, max_x as f32);
        if (next_x <= min_x as f32 && self.vx < 0.0) || (next_x >= max_x as f32 && self.vx > 0.0) {
            self.vx = 0.0;
        }
        let mut next_y = self.y + self.vy * phys_dt;
        if next_y < min_y as f32 {
            next_y = min_y as f32;
            if self.vy < 0.0 {
                self.vy = 0.0;
            }
        }
        self.x = next_x;
        if self.vy >= 0.0 && next_y >= floor_y as f32 {
            self.y = floor_y as f32;
            self.vy = 0.0;
            return (Point::new(self.x.round() as i32, floor_y), true);
        }
        self.y = next_y;
        (
            Point::new(self.x.round() as i32, self.y.round() as i32),
            false,
        )
    }

    fn air_ratio(&self) -> f32 {
        let lift = (self.floor_y as f32 - self.y).max(0.0);
        (lift / self.arc_px.max(1.0)).clamp(0.0, 1.0)
    }

    fn climb_sign(&self) -> f32 {
        (-self.vy / self.vy0.abs().max(1.0)).clamp(-1.0, 1.0)
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) enum CrouchNext {
    Sprint { target_x: i32, dir: f32 },
    Hop { vx: f32, arc_px: f32 },
}

#[derive(Debug, Clone, Copy)]
pub(super) enum FleeMotion {
    Crouch {
        elapsed_ms: u64,
        dur_ms: u64,
        next: CrouchNext,
    },
    Sprint {
        x: f32,
        vx: f32,
        dir: f32,
        target_x: i32,
        max_vx: f32,
        stride_phase: f32,
    },
    Skid {
        x: f32,
        vx: f32,
        v0_abs: f32,
        elapsed_ms: u64,
        dur_ms: u64,
    },
    Hop(Hop),
    Land {
        x: f32,
        vx: f32,
        elapsed_ms: u64,
        dur_ms: u64,
    },
}

/// 供 `pose.rs` 只读采样的第二幕运动子阶段视图。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(in crate::onboard) enum FleeMotionView {
    Idle,
    Crouch { progress: f32 },
    Sprint { speed_ratio: f32, stride_phase: f32 },
    Skid { progress: f32, intensity: f32 },
    Hop { air: f32, climb: f32 },
    Land { progress: f32 },
}

impl FleeState {
    pub fn motion_view(&self) -> FleeMotionView {
        match self.motion {
            None => FleeMotionView::Idle,
            Some(FleeMotion::Crouch {
                elapsed_ms, dur_ms, ..
            }) => FleeMotionView::Crouch {
                progress: (elapsed_ms as f32 / dur_ms.max(1) as f32).clamp(0.0, 1.0),
            },
            Some(FleeMotion::Sprint {
                vx,
                max_vx,
                stride_phase,
                ..
            }) => FleeMotionView::Sprint {
                speed_ratio: (vx.abs() / max_vx.max(1.0)).clamp(0.0, 1.0),
                stride_phase,
            },
            Some(FleeMotion::Skid {
                vx,
                v0_abs,
                elapsed_ms,
                dur_ms,
                ..
            }) => FleeMotionView::Skid {
                progress: (elapsed_ms as f32 / dur_ms.max(1) as f32).clamp(0.0, 1.0),
                intensity: (vx.abs() / v0_abs.max(1.0)).clamp(0.0, 1.0),
            },
            Some(FleeMotion::Hop(h)) => FleeMotionView::Hop {
                air: h.air_ratio(),
                climb: h.climb_sign(),
            },
            Some(FleeMotion::Land {
                elapsed_ms, dur_ms, ..
            }) => FleeMotionView::Land {
                progress: (elapsed_ms as f32 / dur_ms.max(1) as f32).clamp(0.0, 1.0),
            },
        }
    }
}
