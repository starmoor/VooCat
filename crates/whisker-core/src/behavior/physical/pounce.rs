//! 行为层 `Pounce` 扑跃的三阶段物理步进（蓄力扭屁股、腾空前扑、落地压扁缓冲）。

use crate::terrain::{foot_to_win, half_win_w};

use super::super::{
    state::{PouncePhase, PounceState},
    *,
};

const POUNCE_ANTICIPATION_MS: u64 = 260;
const POUNCE_LANDING_MS: u64 = 160;
const POUNCE_MAX_PHYS_DT: f32 = 0.25;
const POUNCE_MIN_IMPACT: f32 = 0.30;
const POUNCE_EXPIRED_MIN_IMPACT: f32 = 0.35;
const POUNCE_MAX_IMPACT: f32 = 0.85;
pub(in crate::behavior) const POUNCE_HIT_RADIUS: f32 = 96.0;

fn finite_or(v: f32, fallback: f32) -> f32 {
    if v.is_finite() { v } else { fallback }
}

/// 清洗非有限负载并按当前地形同步 `PounceState` 的支撑面与水平边界；起跳窗顶消失时安全回退 `work_floor`。
fn sync_pounce_surface(p: &mut PounceState, ctx: &Context, s: f32) {
    let work_min_x = ctx.work.x;
    let work_max_x = ctx
        .work
        .right()
        .saturating_sub(ctx.window.w.max(0))
        .max(work_min_x);
    let work_floor_y = floor_y(&ctx.work, &ctx.window);

    let prev_min_x = p.min_x.min(p.max_x);
    let prev_max_x = p.min_x.max(p.max_x);
    p.x = finite_or(p.x, ctx.window.x as f32);
    p.y = finite_or(p.y, ctx.window.y as f32);
    p.vx = finite_or(p.vx, 0.0);
    p.vy = finite_or(p.vy, 0.0);
    p.impact = finite_or(p.impact, 0.0).clamp(0.0, POUNCE_MAX_IMPACT);

    let half = half_win_w(&ctx.window);
    let foot_x = (p.x.round() as i32).saturating_add(half);
    if let Some(plat) = ctx.terrain.find_platform(p.surface, foot_x) {
        if plat.id.is_work_floor() {
            let (raw_bmin, raw_bmax, gy) = if ctx.support.is_none_or(|id| id.is_work_floor()) {
                grounded_bounds(ctx)
            } else {
                (work_min_x, work_max_x, work_floor_y)
            };
            let bmin = raw_bmin.clamp(work_min_x, work_max_x);
            let bmax = raw_bmax.max(raw_bmin).clamp(bmin, work_max_x);
            p.min_x = prev_min_x.clamp(bmin, bmax);
            p.max_x = prev_max_x.clamp(p.min_x, bmax);
            p.ground_y = gy.clamp(ctx.work.y, work_floor_y);
        } else {
            let min_wx = plat
                .safe_l
                .saturating_sub(half)
                .clamp(work_min_x, work_max_x);
            let max_wx = plat.safe_r.saturating_sub(half).clamp(min_wx, work_max_x);
            let gy = foot_to_win(Point::new(plat.safe_l, plat.y), &ctx.window, s)
                .y
                .clamp(ctx.work.y, work_floor_y);
            p.min_x = min_wx;
            p.max_x = max_wx;
            p.ground_y = gy;
        }
    } else {
        let wf = ctx.terrain.work_floor();
        p.surface = wf.id;
        p.ground_y = work_floor_y;
        p.min_x = work_min_x;
        p.max_x = work_max_x;
    }
}

fn clamp_pounce_x(p: &PounceState) -> i32 {
    (p.x.clamp(p.min_x as f32, p.max_x as f32).round() as i32).clamp(p.min_x, p.max_x)
}

fn pounce_hit_cursor(ctx: &Context, land_win: Point, scale: f32) -> bool {
    let cx = land_win.x.saturating_add(ctx.window.w / 2) as f32;
    let cy = land_win.y.saturating_add(ctx.window.h / 2) as f32;
    ctx.perception.cursor.is_some_and(|c| {
        let d = (c.x as f32 - cx).hypot(c.y as f32 - cy);
        d.is_finite() && d <= POUNCE_HIT_RADIUS * scale
    })
}

fn pounce_paw_point(land_win: Point, window: &Rect, facing_left: bool) -> Point {
    let w = window.w.max(1);
    let h = window.h.max(1);
    let paw_dx = if facing_left { w / 4 } else { (w * 3) / 4 };
    let paw_dy = (h * 4) / 5;
    Point::new(
        land_win.x.saturating_add(paw_dx),
        land_win.y.saturating_add(paw_dy),
    )
}

fn pounce_hit_target(
    ctx: &Context,
    land_win: Point,
    facing_left: bool,
    target: Option<Point>,
    scale: f32,
) -> (bool, Point) {
    let paw = pounce_paw_point(land_win, &ctx.window, facing_left);
    if let Some(fallback_target) = target {
        let dot = ctx.perception.cursor.unwrap_or(fallback_target);
        let cx = land_win.x.saturating_add(ctx.window.w / 2) as f32;
        let cy = land_win.y.saturating_add(ctx.window.h / 2) as f32;
        let d_paw = (dot.x as f32 - paw.x as f32).hypot(dot.y as f32 - paw.y as f32);
        let d_center = (dot.x as f32 - cx).hypot(dot.y as f32 - cy);
        let d = d_paw.min(d_center);
        (d.is_finite() && d <= POUNCE_HIT_RADIUS * scale, paw)
    } else {
        (pounce_hit_cursor(ctx, land_win, scale), paw)
    }
}

impl BehaviorState {
    /// 取出并清空最近一次扑击触地结果快照（供 `World` 写入落地尘土与命中反馈）。
    pub fn take_pounce_outcome(&mut self) -> Option<PounceOutcome> {
        self.last_pounce_outcome.take()
    }

    fn complete_pounce(&mut self, now: MonoMs, hit: bool) {
        self.last_embarrassed_at = (!hit).then_some(now);
        self.runner
            .cooldowns
            .mark_action_completed(Behavior::Pounce, now);
    }

    /// 推进 `Pounce`：蓄力扭屁股 -> `FALL_G` 重力前扑位移 -> 落地压扁缓冲并回传 `LandingEvent`。
    pub(in crate::behavior) fn tick_pounce(
        &mut self,
        now: MonoMs,
        dt_clamped: u64,
        ctx: &Context,
        expired: bool,
    ) -> (TickOutput, StepOutcome) {
        let ActionPayload::Pounce(mut p) = self.runner.active.payload else {
            if expired {
                let hit = pounce_hit_cursor(
                    ctx,
                    Point::new(ctx.window.x, ctx.window.y),
                    safe_scale(ctx.scale),
                );
                self.complete_pounce(now, hit);
                return (TickOutput::default(), StepOutcome::Done);
            }
            return (TickOutput::default(), StepOutcome::Continue);
        };

        let s = safe_scale(ctx.scale);

        // 兜底截止：若外部时钟一次性跨过截止点（如单元测试跳跃推进），先同步当前支撑面（窗顶消失则回退地面），再干净落回。
        if expired {
            let prev_surface = p.surface;
            let was_landing = p.phase == PouncePhase::Landing;
            sync_pounce_surface(&mut p, ctx, s);
            let land_x = clamp_pounce_x(&p);
            let land_win = clamp_point(Point::new(land_x, p.ground_y), &ctx.work, &ctx.window);
            let surface_changed = p.surface != prev_surface;
            let landed = (!was_landing || surface_changed).then(|| {
                let impact = p.impact.clamp(POUNCE_EXPIRED_MIN_IMPACT, POUNCE_MAX_IMPACT);
                p.impact = impact;
                LandingEvent {
                    impact,
                    drop_height_logical: 0.0,
                    from_struggle: false,
                    surface: p.surface,
                }
            });
            let (eval_hit, paw) = pounce_hit_target(ctx, land_win, self.facing_left, p.target, s);
            let hit = p.hit.unwrap_or(eval_hit);
            if p.hit.is_none() {
                p.hit = Some(hit);
                self.last_pounce_outcome = Some(PounceOutcome {
                    at: now,
                    hit,
                    paw,
                    impact: p.impact.clamp(POUNCE_MIN_IMPACT, POUNCE_MAX_IMPACT),
                    targeted: p.target.is_some(),
                });
            }
            p.x = land_win.x as f32;
            p.y = land_win.y as f32;
            p.vx = 0.0;
            p.vy = 0.0;
            p.phase = PouncePhase::Landing;
            self.runner.active.payload = ActionPayload::Pounce(p);
            self.complete_pounce(now, hit);
            return (
                TickOutput {
                    move_to: (land_win != Point::new(ctx.window.x, ctx.window.y))
                        .then_some(land_win),
                    landed,
                },
                StepOutcome::Done,
            );
        }

        let mut out = TickOutput::default();
        match p.phase {
            PouncePhase::Anticipation => {
                p.phase_ms = p.phase_ms.saturating_add(dt_clamped);
                if p.phase_ms >= POUNCE_ANTICIPATION_MS {
                    p.phase = PouncePhase::Flight;
                    p.phase_ms = 0;
                }
            }
            PouncePhase::Flight => {
                p.phase_ms = p.phase_ms.saturating_add(dt_clamped);
                if dt_clamped > 0 {
                    // 若起跳平台仍在地形图中，实时对齐其安全边界；若窗顶消失则回退工作区地面。
                    sync_pounce_surface(&mut p, ctx, s);

                    let phys_dt = (dt_clamped as f32 / 1000.0).min(POUNCE_MAX_PHYS_DT);
                    let max_vy = MAX_FALL_VY * s;
                    p.vy = finite_or(p.vy + FALL_G * s * phys_dt, p.vy).clamp(-max_vy, max_vy);
                    let min_x_f = p.min_x as f32;
                    let max_x_f = p.max_x as f32;
                    let raw_next_x = finite_or(p.x + p.vx * phys_dt, p.x);
                    let next_x = raw_next_x.clamp(min_x_f, max_x_f);
                    if (next_x <= min_x_f && p.vx < 0.0)
                        || (next_x >= max_x_f && p.vx > 0.0)
                        || p.vx == 0.0
                    {
                        p.vx = 0.0;
                    }
                    let mut next_y = finite_or(p.y + p.vy * phys_dt, p.y);
                    if next_y < ctx.work.y as f32 {
                        next_y = ctx.work.y as f32;
                        if p.vy < 0.0 {
                            p.vy = 0.0;
                        }
                    }
                    p.x = next_x;
                    if p.vy >= 0.0 && next_y >= p.ground_y as f32 {
                        let impact = geom::landing_impact(p.vy, s)
                            .clamp(POUNCE_MIN_IMPACT, POUNCE_MAX_IMPACT);
                        let land_win = clamp_point(
                            Point::new(clamp_pounce_x(&p), p.ground_y),
                            &ctx.work,
                            &ctx.window,
                        );
                        let (hit, paw) =
                            pounce_hit_target(ctx, land_win, self.facing_left, p.target, s);
                        p.x = land_win.x as f32;
                        p.y = land_win.y as f32;
                        p.vx = 0.0;
                        p.vy = 0.0;
                        p.impact = impact;
                        p.hit = Some(hit);
                        p.phase = PouncePhase::Landing;
                        p.phase_ms = 0;
                        self.last_pounce_outcome = Some(PounceOutcome {
                            at: now,
                            hit,
                            paw,
                            impact,
                            targeted: p.target.is_some(),
                        });
                        out = TickOutput {
                            move_to: Some(land_win),
                            landed: Some(LandingEvent {
                                impact,
                                drop_height_logical: 0.0,
                                from_struggle: false,
                                surface: p.surface,
                            }),
                        };
                    } else {
                        p.y = next_y;
                        let next_win = clamp_point(
                            Point::new(clamp_pounce_x(&p), p.y.round() as i32),
                            &ctx.work,
                            &ctx.window,
                        );
                        out.move_to = Some(next_win);
                    }
                }
            }
            PouncePhase::Landing => {
                p.phase_ms = p.phase_ms.saturating_add(dt_clamped);
                if p.phase_ms >= POUNCE_LANDING_MS {
                    let land_win = Point::new(p.x.round() as i32, p.y.round() as i32);
                    let hit = if p.target.is_some() {
                        p.hit.unwrap_or_else(|| {
                            pounce_hit_target(ctx, land_win, self.facing_left, p.target, s).0
                        })
                    } else {
                        pounce_hit_cursor(ctx, land_win, s)
                    };
                    self.complete_pounce(now, hit);
                    self.runner.active.payload = ActionPayload::Pounce(p);
                    return (out, StepOutcome::Done);
                }
            }
        }
        self.runner.active.payload = ActionPayload::Pounce(p);
        (out, StepOutcome::Continue)
    }
}
