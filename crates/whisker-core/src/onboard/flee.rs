//! 第二幕惊逃与追逐逻辑：起初敏捷上蹿下跳躲避光标，随后逐渐减速喘气让用户捉住安抚（全腾空统一 `FALL_G` 重力积分）。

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
/// 首次向最远底角窜逃的抛物线弹跳高度（逻辑像素）。
const INITIAL_DASH_ARC: f32 = 84.0;
/// 每次躲避的最小间隔，避免光标贴近时连帧瞬移。
const DODGE_COOLDOWN_MS: u64 = 240;
/// 敏捷阶段触发躲避的光标距离，逻辑像素。
const DODGE_TRIGGER_LOGICAL: f32 = 260.0;
/// 喘气阶段触发安抚的光标距离，逻辑像素。
const CALM_DISTANCE_LOGICAL: f32 = 240.0;
/// 各次躲避的基础弹跳高度（逻辑像素），高低错落呈上蹿下跳。
const DODGE_ARCS: [f32; 4] = [240.0, 140.0, 195.0, 85.0];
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
    fn launch(start: Point, end: Point, arc_px: f32, floor_y: i32, scale: f32) -> Self {
        let g = FALL_G * scale;
        let clamped_arc = arc_px.max(24.0 * scale);
        let vy0 = -(2.0 * g * clamped_arc).sqrt().min(MAX_FALL_VY * scale);
        let t_air = (2.0 * (-vy0) / g).max(0.22);
        let vx = (end.x - start.x) as f32 / t_air;
        Self {
            x: start.x as f32,
            y: start.y as f32,
            vx,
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
            self.vx = 0.0;
            self.vy = 0.0;
            return (Point::new(self.x.round() as i32, floor_y), true);
        }
        self.y = next_y;
        (
            Point::new(self.x.round() as i32, self.y.round() as i32),
            false,
        )
    }

    /// 当前腾空比例（0 在地面，1 在最高点）。
    fn air_ratio(&self) -> f32 {
        let lift = (self.floor_y as f32 - self.y).max(0.0);
        (lift / self.arc_px.max(1.0)).clamp(0.0, 1.0)
    }

    /// 竖直速度符号（>0 上升，<0 下落），用于轻微抬头/低头倾角。
    fn climb_sign(&self) -> f32 {
        (-self.vy / self.vy0.abs().max(1.0)).clamp(-1.0, 1.0)
    }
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
    hop: Option<Hop>,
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

    pub fn is_moving(&self) -> bool {
        self.hop.is_some()
    }

    pub fn is_exhausted(&self) -> bool {
        self.dodges >= FLEE_MAX_DODGES || self.active_ms >= FLEE_EXHAUST_MS
    }

    pub fn tired_ratio(&self) -> f32 {
        let by_dodge = f32::from(self.dodges) / f32::from(FLEE_MAX_DODGES);
        let by_time = self.active_ms as f32 / FLEE_EXHAUST_MS as f32;
        by_dodge.max(by_time).clamp(0.0, 1.0)
    }

    pub fn hop_air_ratio(&self) -> f32 {
        self.hop.map_or(0.0, |h| h.air_ratio())
    }

    pub fn hop_climb_sign(&self) -> f32 {
        self.hop.map_or(0.0, |h| h.climb_sign())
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
        let safe_scale = if ctx.scale.is_finite() {
            ctx.scale.max(0.5)
        } else {
            1.0
        };
        let min_x = ctx.area.x;
        let max_x = ctx.area.right().saturating_sub(ctx.size.x).max(ctx.area.x);
        let min_y = ctx.area.y;
        let max_y = ctx.area.bottom().saturating_sub(ctx.size.y).max(ctx.area.y);
        let max_arc = (max_y - min_y).max(0) as f32;

        // 若尚未抵达最远底角，僵住结束后按统一重力弧线窜跳过去；若第一幕已窜到角落，直接进入戒备台词。
        if !self.started_dash {
            self.started_dash = true;
            let end = farthest_corner(ctx.area, ctx.size, ctx.cursor);
            let corner_tol = (24.0 * safe_scale).round() as i32;
            if (end.x - ctx.cur_pos.x).abs() > corner_tol {
                out.facing_left = Some(end.x < ctx.cur_pos.x);
                out.sound = Some((SoundCue::Jump, 0.72));
                self.hop = Some(Hop::launch(
                    ctx.cur_pos,
                    end,
                    (INITIAL_DASH_ARC * safe_scale).min(max_arc),
                    max_y,
                    safe_scale,
                ));
            } else {
                out.speech = Some(self.land_line());
            }
        }

        self.active_ms = self.active_ms.saturating_add(dt);

        if let Some(mut hop) = self.hop {
            let (next, landed) = hop.step(dt, min_x, max_x, min_y, max_y, safe_scale);
            if landed {
                self.hop = None;
                self.rest_ms = 0;
                out.speech = Some(self.land_line());
                out.sound = Some((SoundCue::Land, 0.65));
            } else {
                self.hop = Some(hop);
            }
            if next != ctx.cur_pos {
                out.pos = Some(next);
            }
        } else {
            self.rest_ms = self.rest_ms.saturating_add(dt);
            if self.is_exhausted() {
                out.speech = Some("呼……跑不动了……");
            }
            if let Some(c) = ctx.cursor {
                let dist = cursor_distance(ctx.cur_pos, ctx.size, c);
                let tired = self.tired_ratio();
                let trigger = f64::from(DODGE_TRIGGER_LOGICAL * safe_scale * (1.0 - 0.25 * tired));
                if !self.is_exhausted() && self.rest_ms >= DODGE_COOLDOWN_MS && dist <= trigger {
                    let hop = self.plan_dodge(ctx, c, safe_scale, max_y, max_arc);
                    out.facing_left = Some(hop.vx < 0.0);
                    out.sound = Some((SoundCue::Chirp, 0.72));
                    out.speech = Some(if self.dodges <= 2 {
                        "咪呀！别抓我！"
                    } else {
                        "呼……离我远点……"
                    });
                    self.hop = Some(hop);
                    self.rest_ms = 0;
                } else if self.is_exhausted()
                    && dist <= f64::from(CALM_DISTANCE_LOGICAL * safe_scale)
                {
                    out.calm = true;
                }
            }
        }

        if self.active_ms >= FLEE_AUTO_CALM_MS {
            out.calm = true;
        }
        out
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

    fn plan_dodge(
        &mut self,
        ctx: FleeCtx,
        cursor: Point,
        scale: f32,
        floor_y: i32,
        max_arc: f32,
    ) -> Hop {
        let idx = usize::from(self.dodges).min(DODGE_ARCS.len() - 1);
        let tired = self.tired_ratio();
        let max_x = ctx.area.right().saturating_sub(ctx.size.x).max(ctx.area.x);
        let cat_cx = i64::from(ctx.cur_pos.x) + i64::from(ctx.size.x) / 2;
        let away_dir: f32 = if i64::from(cursor.x) >= cat_cx {
            -1.0
        } else {
            1.0
        };
        let reach = (540.0 * (1.0 - 0.56 * tired)).max(190.0) * scale;
        let candidate = (ctx.cur_pos.x as f32 + away_dir * reach)
            .round()
            .clamp(ctx.area.x as f32, max_x as f32) as i32;
        // 已被逼到墙角退无可退时，越过光标反向跳向另一侧。
        let min_step = (120.0 * scale) as i32;
        let end_x = if (candidate - ctx.cur_pos.x).abs() < min_step && max_x > ctx.area.x {
            (ctx.cur_pos.x as f32 - away_dir * reach * 1.15)
                .round()
                .clamp(ctx.area.x as f32, max_x as f32) as i32
        } else {
            candidate
        };
        let arc_px = (DODGE_ARCS[idx] * scale).min(max_arc);
        self.dodges = self.dodges.saturating_add(1);
        Hop::launch(
            ctx.cur_pos,
            Point::new(end_x, floor_y),
            arc_px,
            floor_y,
            scale,
        )
    }
}

fn cursor_distance(pos: Point, size: Point, cursor: Point) -> f64 {
    let cx = i64::from(pos.x) + i64::from(size.x) / 2;
    let cy = i64::from(pos.y) + i64::from(size.y) * 2 / 3;
    let dx = (i64::from(cursor.x) - cx) as f64;
    let dy = (i64::from(cursor.y) - cy) as f64;
    dx.hypot(dy)
}
