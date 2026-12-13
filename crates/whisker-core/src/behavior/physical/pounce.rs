//! 行为层 `Pounce` 扑跃的三阶段物理步进（蓄力扭屁股、腾空前扑、落地压扁缓冲）。

use crate::terrain::foot_to_win;

use super::super::{state::PouncePhase, *};

impl BehaviorState {
    /// 推进 `Pounce`：蓄力扭屁股 -> `FALL_G` 重力前扑位移 -> 落地压扁缓冲并回传 `LandingEvent`。
    pub(in crate::behavior) fn tick_pounce(
        &mut self,
        now: MonoMs,
        dt_clamped: u64,
        ctx: &Context,
        expired: bool,
    ) -> (TickOutput, StepOutcome) {
        const POUNCE_ANTICIPATION_MS: u64 = 260;
        const POUNCE_LANDING_MS: u64 = 160;
        const POUNCE_MAX_PHYS_DT: f32 = 0.25;

        let ActionPayload::Pounce(mut p) = self.runner.active.payload else {
            if expired {
                self.last_embarrassed_at = Some(now);
                self.runner
                    .cooldowns
                    .mark_action_completed(Behavior::Pounce, now);
                return (TickOutput::default(), StepOutcome::Done);
            }
            return (TickOutput::default(), StepOutcome::Continue);
        };

        // 兜底截止：若外部时钟一次性跨过截止点（如单元测试跳跃推进），干净收尾并落回地面。
        if expired {
            let land_x = (p.x.round() as i32).clamp(p.min_x, p.max_x);
            let land_win = clamp_point(Point::new(land_x, p.ground_y), &ctx.work, &ctx.window);
            let landed = (p.phase != PouncePhase::Landing).then_some(LandingEvent {
                impact: p.impact.max(0.35),
                drop_height_logical: 0.0,
                from_struggle: false,
                surface: p.surface,
            });
            self.last_embarrassed_at = Some(now);
            self.runner
                .cooldowns
                .mark_action_completed(Behavior::Pounce, now);
            return (
                TickOutput {
                    move_to: (land_win != Point::new(ctx.window.x, ctx.window.y))
                        .then_some(land_win),
                    landed,
                },
                StepOutcome::Done,
            );
        }

        let s = safe_scale(ctx.scale);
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
                    if let Some(plat) = ctx.terrain.platforms().iter().find(|pl| pl.id == p.surface)
                    {
                        if plat.id.is_work_floor() {
                            let (bmin, bmax, gy) = grounded_bounds(ctx);
                            p.min_x = p.min_x.max(bmin);
                            p.max_x = p.max_x.min(bmax).max(p.min_x);
                            p.ground_y = gy;
                        } else {
                            let half = crate::terrain::half_win_w(&ctx.window);
                            let min_wx = plat.safe_l.saturating_sub(half);
                            let max_wx = plat.safe_r.saturating_sub(half).max(min_wx);
                            let gy = foot_to_win(Point::new(plat.safe_l, plat.y), &ctx.window, s).y;
                            p.min_x = min_wx;
                            p.max_x = max_wx;
                            p.ground_y = gy;
                        }
                    } else {
                        let wf = ctx.terrain.work_floor();
                        p.surface = wf.id;
                        p.ground_y = floor_y(&ctx.work, &ctx.window);
                        p.min_x = ctx.work.x;
                        p.max_x = ctx
                            .work
                            .right()
                            .saturating_sub(ctx.window.w)
                            .max(ctx.work.x);
                    }

                    let phys_dt = (dt_clamped as f32 / 1000.0).min(POUNCE_MAX_PHYS_DT);
                    p.vy = (p.vy + FALL_G * s * phys_dt).clamp(-MAX_FALL_VY * s, MAX_FALL_VY * s);
                    let next_x = (p.x + p.vx * phys_dt).clamp(p.min_x as f32, p.max_x as f32);
                    if (next_x <= p.min_x as f32 && p.vx < 0.0)
                        || (next_x >= p.max_x as f32 && p.vx > 0.0)
                    {
                        p.vx = 0.0;
                    }
                    let mut next_y = p.y + p.vy * phys_dt;
                    if next_y < ctx.work.y as f32 {
                        next_y = ctx.work.y as f32;
                        if p.vy < 0.0 {
                            p.vy = 0.0;
                        }
                    }
                    p.x = next_x;
                    if p.vy >= 0.0 && next_y >= p.ground_y as f32 {
                        let impact = geom::landing_impact(p.vy, s).clamp(0.30, 0.85);
                        p.y = p.ground_y as f32;
                        p.vx = 0.0;
                        p.vy = 0.0;
                        p.impact = impact;
                        p.phase = PouncePhase::Landing;
                        p.phase_ms = 0;
                        let land_win = clamp_point(
                            Point::new(p.x.round() as i32, p.ground_y),
                            &ctx.work,
                            &ctx.window,
                        );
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
                            Point::new(p.x.round() as i32, p.y.round() as i32),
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
                    self.last_embarrassed_at = Some(now);
                    self.runner
                        .cooldowns
                        .mark_action_completed(Behavior::Pounce, now);
                    self.runner.active.payload = ActionPayload::Pounce(p);
                    return (out, StepOutcome::Done);
                }
            }
        }
        self.runner.active.payload = ActionPayload::Pounce(p);
        (out, StepOutcome::Continue)
    }
}
