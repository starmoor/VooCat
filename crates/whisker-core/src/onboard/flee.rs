//! 第二幕惊逃与追逐物理状态机：真猫蓄力 → 贴地加速狂奔与急刹滑停 + 限速抛物线躲避弹跳与落地缓冲（全腾空统一 `FALL_G` 重力积分）。
//! 子模块导航：运动积分 `motion`。

use crate::sound::SoundCue;

use super::{Point, Rect, farthest_corner};

mod motion;
pub(super) use motion::FleeMotionView;
use motion::{
    CROUCH_HOP_MS, CROUCH_SPRINT_MS, CrouchNext, FleeMotion, MAX_HOP_VX_FRESH, MAX_HOP_VX_TIRED,
    SPRINT_MAX_VX_FRESH, SPRINT_MAX_VX_TIRED,
};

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
/// 各次躲避的克制弧高（逻辑像素，75–155 区间），由 `FALL_G` 自然决定滞空与落点。
const DODGE_ARCS: [f32; 4] = [148.0, 112.0, 134.0, 82.0];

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
