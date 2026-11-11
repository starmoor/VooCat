//! 第二幕惊逃与追逐物理状态机：真猫蓄力 → 贴地加速狂奔与急刹滑停 + 限速抛物线躲避弹跳与落地缓冲（全腾空统一 `FALL_G` 重力积分）。

use crate::{sound::SoundCue, terrain::FALL_G};

use super::{Point, Rect, farthest_corner};

/// 落地瞬间惊恐僵住的时长，毫秒。
pub(super) const FLEE_FREEZE_MS: u64 = 500;
/// 无人操作时自动缓过来的兜底时长（自僵住结束起算，对应规格 20–30 秒）。
pub(super) const FLEE_AUTO_CALM_MS: u64 = 24_000;
/// 敏捷躲避的最大次数；达到后喘气减速，靠近即可安抚。
pub(super) const FLEE_MAX_DODGES: u8 = 4;
/// 自僵住结束起满此时长后同样进入喘气可捉住状态。
const FLEE_EXHAUST_MS: u64 = 14_000;
/// 每次躲避完成（含落地缓冲）后的最小恢复间隔，毫秒。
const DODGE_COOLDOWN_MS: u64 = 220;
/// 敏捷阶段触发躲避的光标距离，逻辑像素。
const DODGE_TRIGGER_LOGICAL: f32 = 260.0;
/// 喘气阶段触发安抚的光标距离，逻辑像素。
const CALM_DISTANCE_LOGICAL: f32 = 240.0;

/// 起跑/起跳前的蓄力时长，毫秒（杜绝静止一帧瞬发）。
const CROUCH_SPRINT_MS: u64 = 110;
const CROUCH_HOP_MS: u64 = 90;
/// 落地压扁缓冲与余速轻滑时长，毫秒。
const LAND_MS: u64 = 120;
/// 急刹滑停时长下限与上限，毫秒。
const SKID_MIN_MS: u64 = 150;
const SKID_MAX_MS: u64 = 200;

/// 贴地奔跑加速度与限速（逻辑像素/秒²、逻辑像素/秒）。
const SPRINT_ACCEL_LOGICAL: f32 = 2000.0;
const SPRINT_START_VX_LOGICAL: f32 = 150.0;
const SPRINT_MAX_VX_FRESH: f32 = 580.0;
const SPRINT_MAX_VX_TIRED: f32 = 280.0;
/// 急刹高摩擦减速度（逻辑像素/秒²）。
const SKID_DECEL_LOGICAL: f32 = 3200.0;
/// 躲避抛物线水平初速度上限（逻辑像素/秒），严禁拿距离硬除滞空时间反算超音速。
const MAX_HOP_VX_FRESH: f32 = 560.0;
const MAX_HOP_VX_TIRED: f32 = 300.0;
/// 各次躲避的克制弧高（逻辑像素，75–155 区间），由 `FALL_G` 自然决定滞空与落点。
const DODGE_ARCS: [f32; 4] = [148.0, 112.0, 134.0, 82.0];
const MAX_FALL_VY: f32 = 1400.0;

#[derive(Debug, Clone, Copy)]
struct Hop {
    x: f32,
    y: f32,
    vx: f32,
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
enum CrouchNext {
    Sprint { target_x: i32, dir: f32 },
    Hop { vx: f32, arc_px: f32 },
}

#[derive(Debug, Clone, Copy)]
enum FleeMotion {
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
pub(super) enum FleeMotionView {
    Idle,
    Crouch { progress: f32 },
    Sprint { speed_ratio: f32, stride_phase: f32 },
    Skid { progress: f32, intensity: f32 },
    Hop { air: f32, climb: f32 },
    Land { progress: f32 },
}

/// 推进第二幕惊逃所需的环境上下文。
#[derive(Clone, Copy)]
pub(super) struct FleeCtx {
    pub cur_pos: Point,
    pub cursor: Option<Point>,
    pub area: Rect,
    pub size: Point,
    pub scale: f32,
}

/// 推进一拍第二幕逃跑后的结果。
pub(super) struct FleeTick {
    pub pos: Option<Point>,
    pub facing_left: Option<bool>,
    pub speech: Option<&'static str>,
    pub calm: bool,
    pub sound: Option<(SoundCue, f32)>,
}

/// 第二幕逃跑子状态。
#[derive(Debug, Clone, Default)]
pub(super) struct FleeState {
    started_dash: bool,
    active_ms: u64,
    rest_ms: u64,
    dodges: u8,
    had_cursor: bool,
    motion: Option<FleeMotion>,
}

impl FleeState {
    pub fn reset(&mut self, cursor: Option<Point>) {
        *self = Self {
            had_cursor: cursor.is_some(),
            ..Self::default()
        };
    }

    pub fn had_cursor(&self) -> bool {
        self.had_cursor
    }

    pub fn is_exhausted(&self) -> bool {
        self.dodges >= FLEE_MAX_DODGES || self.active_ms >= FLEE_EXHAUST_MS
    }

    pub fn tired_ratio(&self) -> f32 {
        let by_dodge = f32::from(self.dodges) / f32::from(FLEE_MAX_DODGES);
        let by_time = self.active_ms as f32 / FLEE_EXHAUST_MS as f32;
        by_dodge.max(by_time).clamp(0.0, 1.0)
    }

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

    #[cfg(test)]
    pub fn dodges(&self) -> u8 {
        self.dodges
    }

    pub fn tick(&mut self, act_ms: u64, dt: u64, ctx: FleeCtx) -> FleeTick {
        let mut out = FleeTick {
            pos: None,
            facing_left: None,
            speech: None,
            calm: false,
            sound: None,
        };
        if ctx.cursor.is_some() {
            self.had_cursor = true;
        }
        if act_ms < FLEE_FREEZE_MS {
            return out;
        }
        let scale = if ctx.scale.is_finite() {
            ctx.scale.max(0.5)
        } else {
            1.0
        };
        let min_x = ctx.area.x;
        let max_x = ctx.area.right().saturating_sub(ctx.size.x).max(ctx.area.x);
        let min_y = ctx.area.y;
        let floor_y = ctx.area.bottom().saturating_sub(ctx.size.y).max(ctx.area.y);
        let max_arc = (floor_y - min_y).max(0) as f32;

        // 若尚未抵达最远底角，僵住结束后先蓄力再贴地四足加速奔跑 + 急刹滑停；若已在角落，直接戒备。
        if !self.started_dash {
            self.started_dash = true;
            let end = farthest_corner(ctx.area, ctx.size, ctx.cursor);
            let corner_tol = (24.0 * scale).round() as i32;
            if (end.x - ctx.cur_pos.x).abs() > corner_tol {
                let dir = if end.x < ctx.cur_pos.x { -1.0 } else { 1.0 };
                out.facing_left = Some(dir < 0.0);
                self.motion = Some(FleeMotion::Crouch {
                    elapsed_ms: 0,
                    dur_ms: CROUCH_SPRINT_MS,
                    next: CrouchNext::Sprint {
                        target_x: end.x,
                        dir,
                    },
                });
            } else {
                out.speech = Some(self.land_line());
            }
        }

        self.active_ms = self.active_ms.saturating_add(dt);

        if let Some(motion) = self.motion {
            self.step_motion(
                motion,
                dt,
                ctx,
                (min_x, max_x, min_y, floor_y),
                scale,
                &mut out,
            );
        } else {
            self.step_idle(dt, ctx, scale, max_arc, &mut out);
        }

        if self.active_ms >= FLEE_AUTO_CALM_MS {
            out.calm = true;
        }
        out
    }

    fn step_motion(
        &mut self,
        motion: FleeMotion,
        dt: u64,
        ctx: FleeCtx,
        bounds: (i32, i32, i32, i32),
        scale: f32,
        out: &mut FleeTick,
    ) {
        let (min_x, max_x, min_y, floor_y) = bounds;
        let phys_dt = (dt as f32 / 1000.0).min(0.25);
        match motion {
            FleeMotion::Crouch {
                elapsed_ms,
                dur_ms,
                next,
            } => {
                let next_ms = elapsed_ms.saturating_add(dt);
                if next_ms < dur_ms {
                    self.motion = Some(FleeMotion::Crouch {
                        elapsed_ms: next_ms,
                        dur_ms,
                        next,
                    });
                    return;
                }
                match next {
                    CrouchNext::Sprint { target_x, dir } => {
                        let max_vx = self.sprint_max_vx(scale);
                        out.facing_left = Some(dir < 0.0);
                        out.sound = Some((SoundCue::Jump, 0.58));
                        self.motion = Some(FleeMotion::Sprint {
                            x: ctx.cur_pos.x as f32,
                            vx: dir * (SPRINT_START_VX_LOGICAL * scale).min(max_vx),
                            dir,
                            target_x,
                            max_vx,
                            stride_phase: 0.0,
                        });
                    }
                    CrouchNext::Hop { vx, arc_px } => {
                        out.facing_left = Some(vx < 0.0);
                        out.sound = Some((SoundCue::Jump, 0.70));
                        self.motion = Some(FleeMotion::Hop(Hop::launch_clamped(
                            ctx.cur_pos,
                            vx,
                            arc_px,
                            floor_y,
                            scale,
                        )));
                    }
                }
            }
            FleeMotion::Sprint {
                mut x,
                mut vx,
                dir,
                target_x,
                max_vx,
                mut stride_phase,
            } => {
                let accel = SPRINT_ACCEL_LOGICAL * scale;
                vx = (vx + dir * accel * phys_dt).clamp(-max_vx, max_vx);
                let step_x = x + vx * phys_dt;
                let clamped_x = step_x.clamp(min_x as f32, max_x as f32);
                let hit_edge = (clamped_x <= min_x as f32 && dir < 0.0)
                    || (clamped_x >= max_x as f32 && dir > 0.0);
                let dist_to_target = (target_x as f32 - clamped_x) * dir;
                let brake_dist = (vx * vx) / (2.0 * SKID_DECEL_LOGICAL * scale) + 6.0 * scale;
                stride_phase += (vx.abs() / (scale * 24.0)) * phys_dt;
                x = clamped_x;
                let next_pt = Point::new(x.round() as i32, floor_y);
                if next_pt != ctx.cur_pos {
                    out.pos = Some(next_pt);
                }
                if hit_edge || dist_to_target <= brake_dist {
                    let v0 = vx.abs();
                    if v0 > 60.0 * scale && !hit_edge {
                        let dur_ms = ((v0 / (SKID_DECEL_LOGICAL * scale)) * 1000.0)
                            .round()
                            .clamp(SKID_MIN_MS as f32, SKID_MAX_MS as f32)
                            as u64;
                        self.motion = Some(FleeMotion::Skid {
                            x,
                            vx,
                            v0_abs: v0,
                            elapsed_ms: 0,
                            dur_ms,
                        });
                    } else {
                        self.motion = None;
                        self.rest_ms = 0;
                        out.speech = Some(self.land_line());
                    }
                } else {
                    self.motion = Some(FleeMotion::Sprint {
                        x,
                        vx,
                        dir,
                        target_x,
                        max_vx,
                        stride_phase,
                    });
                }
            }
            FleeMotion::Skid {
                mut x,
                mut vx,
                v0_abs,
                elapsed_ms,
                dur_ms,
            } => {
                let next_ms = elapsed_ms.saturating_add(dt);
                let decel = v0_abs / (dur_ms.max(1) as f32 / 1000.0);
                let sign = vx.signum();
                let new_speed = (vx.abs() - decel * phys_dt).max(0.0);
                let avg_vx = sign * 0.5 * (vx.abs() + new_speed);
                x = (x + avg_vx * phys_dt).clamp(min_x as f32, max_x as f32);
                vx = sign * new_speed;
                let next_pt = Point::new(x.round() as i32, floor_y);
                if next_pt != ctx.cur_pos {
                    out.pos = Some(next_pt);
                }
                if next_ms >= dur_ms || new_speed < 4.0 * scale {
                    self.motion = None;
                    self.rest_ms = 0;
                    out.speech = Some(self.land_line());
                } else {
                    self.motion = Some(FleeMotion::Skid {
                        x,
                        vx,
                        v0_abs,
                        elapsed_ms: next_ms,
                        dur_ms,
                    });
                }
            }
            FleeMotion::Hop(mut hop) => {
                let (next_pt, landed) = hop.step(dt, min_x, max_x, min_y, floor_y, scale);
                if next_pt != ctx.cur_pos {
                    out.pos = Some(next_pt);
                }
                if landed {
                    out.sound = Some((SoundCue::Land, 0.65));
                    out.speech = Some(self.land_line());
                    self.motion = Some(FleeMotion::Land {
                        x: hop.x,
                        vx: hop.vx * 0.25,
                        elapsed_ms: 0,
                        dur_ms: LAND_MS,
                    });
                } else {
                    self.motion = Some(FleeMotion::Hop(hop));
                }
            }
            FleeMotion::Land {
                mut x,
                mut vx,
                elapsed_ms,
                dur_ms,
            } => {
                let next_ms = elapsed_ms.saturating_add(dt);
                x = (x + vx * phys_dt).clamp(min_x as f32, max_x as f32);
                vx *= (1.0 - phys_dt * 12.0).max(0.0);
                let next_pt = Point::new(x.round() as i32, floor_y);
                if next_pt != ctx.cur_pos {
                    out.pos = Some(next_pt);
                }
                if next_ms >= dur_ms {
                    self.motion = None;
                    self.rest_ms = 0;
                } else {
                    self.motion = Some(FleeMotion::Land {
                        x,
                        vx,
                        elapsed_ms: next_ms,
                        dur_ms,
                    });
                }
            }
        }
    }

    fn step_idle(&mut self, dt: u64, ctx: FleeCtx, scale: f32, max_arc: f32, out: &mut FleeTick) {
        self.rest_ms = self.rest_ms.saturating_add(dt);
        if self.is_exhausted() {
            out.speech = Some("呼……跑不动了……");
        }
        let Some(c) = ctx.cursor else {
            return;
        };
        let dist = cursor_distance(ctx.cur_pos, ctx.size, c);
        let tired = self.tired_ratio();
        let trigger = f64::from(DODGE_TRIGGER_LOGICAL * scale * (1.0 - 0.25 * tired));
        if !self.is_exhausted() && self.rest_ms >= DODGE_COOLDOWN_MS && dist <= trigger {
            let (vx, arc_px) = self.plan_dodge(ctx, c, scale, max_arc);
            out.facing_left = Some(vx < 0.0);
            out.sound = Some((SoundCue::Chirp, 0.72));
            out.speech = Some(if self.dodges <= 2 {
                "咪呀！别抓我！"
            } else {
                "呼……离我远点……"
            });
            self.motion = Some(FleeMotion::Crouch {
                elapsed_ms: 0,
                dur_ms: CROUCH_HOP_MS,
                next: CrouchNext::Hop { vx, arc_px },
            });
            self.rest_ms = 0;
        } else if self.is_exhausted() && dist <= f64::from(CALM_DISTANCE_LOGICAL * scale) {
            out.calm = true;
        }
    }

    fn sprint_max_vx(&self, scale: f32) -> f32 {
        let tired = self.tired_ratio();
        let logical = SPRINT_MAX_VX_FRESH + (SPRINT_MAX_VX_TIRED - SPRINT_MAX_VX_FRESH) * tired;
        logical * scale
    }

    fn land_line(&self) -> &'static str {
        if self.is_exhausted() {
            "呼……跑不动了……"
        } else if self.dodges == 0 {
            "别、别过来……"
        } else {
            "别抓我……"
        }
    }

    fn plan_dodge(&mut self, ctx: FleeCtx, cursor: Point, scale: f32, max_arc: f32) -> (f32, f32) {
        let idx = usize::from(self.dodges).min(DODGE_ARCS.len() - 1);
        let tired = self.tired_ratio();
        let min_x = ctx.area.x;
        let max_x = ctx.area.right().saturating_sub(ctx.size.x).max(ctx.area.x);
        let cat_cx = i64::from(ctx.cur_pos.x) + i64::from(ctx.size.x) / 2;
        let mut dir: f32 = if i64::from(cursor.x) >= cat_cx {
            -1.0
        } else {
            1.0
        };
        // 已被逼到墙角退无可退时，越过光标反向跳向另一侧。
        let margin = (130.0 * scale) as i32;
        if (dir < 0.0 && ctx.cur_pos.x - min_x < margin)
            || (dir > 0.0 && max_x - ctx.cur_pos.x < margin)
        {
            dir = -dir;
        }
        let speed_logical = (MAX_HOP_VX_FRESH * (1.0 - 0.45 * tired)).max(MAX_HOP_VX_TIRED);
        let vx = dir * speed_logical * scale;
        let arc_px = (DODGE_ARCS[idx] * scale).min(max_arc);
        self.dodges = self.dodges.saturating_add(1);
        (vx, arc_px)
    }
}

fn cursor_distance(pos: Point, size: Point, cursor: Point) -> f64 {
    let cx = i64::from(pos.x) + i64::from(size.x) / 2;
    let cy = i64::from(pos.y) + i64::from(size.y) * 2 / 3;
    let dx = (i64::from(cursor.x) - cx) as f64;
    let dy = (i64::from(cursor.y) - cy) as f64;
    dx.hypot(dy)
}

#[cfg(test)]
#[path = "flee_tests.rs"]
mod flee_tests;
