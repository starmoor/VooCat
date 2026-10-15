//! 下落（`Drop`）物理推进：重力积分、水平阻尼、连续单向防隧穿平台扫描与落地缓冲。

use crate::terrain::{foot_off_y, foot_to_win, foot_x_bounds, win_to_foot};

use super::*;

const DROP_DRAG_RATE: f32 = 2.5;
const DROP_MAX_PHYS_DT: f32 = 0.25;

impl BehaviorState {
    /// 推进 `Drop`：空中受重力下落并沿 `TerrainMap` 连续单向扫描（防高速隧穿），触地后走完 180ms 压扁缓冲。
    pub(super) fn tick_drop(
        &mut self,
        now: MonoMs,
        dt_clamped: u64,
        ctx: &Context,
    ) -> (TickOutput, StepOutcome) {
        let ActionPayload::Drop {
            vx,
            vy,
            start_y,
            from_struggle,
            landing_ms,
            impact,
        } = &mut self.runner.active.payload
        else {
            return (TickOutput::default(), StepOutcome::Done);
        };

        if let Some(ms) = landing_ms {
            let next = ms.saturating_add(dt_clamped);
            if next >= DROP_LANDING_MS {
                self.runner
                    .cooldowns
                    .mark_action_completed(Behavior::Drop, now);
                return (TickOutput::default(), StepOutcome::Done);
            }
            *ms = next;
            return (TickOutput::default(), StepOutcome::Continue);
        }

        if dt_clamped == 0 {
            return (TickOutput::default(), StepOutcome::Continue);
        }

        let phys_dt = (dt_clamped as f32 / 1000.0).min(DROP_MAX_PHYS_DT);
        let s = safe_scale(ctx.scale);
        let prev_win = Point::new(ctx.window.x, ctx.window.y);
        let prev_foot = win_to_foot(prev_win, &ctx.window, s);
        let (min_fx, max_fx) = foot_x_bounds(&ctx.work, &ctx.window);
        let min_fy = ctx.work.y.saturating_add(foot_off_y(s));
        let wf = ctx.terrain.work_floor();

        if !vx.is_finite() {
            *vx = 0.0;
        }
        if !vy.is_finite() {
            *vy = 0.0;
        }
        *vy = (*vy + FALL_G * s * phys_dt).clamp(-MAX_FALL_VY * s, MAX_FALL_VY * s);
        *vx *= (-DROP_DRAG_RATE * phys_dt).exp();

        let raw_fx = (f64::from(prev_foot.x) + f64::from(*vx) * f64::from(phys_dt)).round() as i32;
        let next_fx = raw_fx.clamp(min_fx, max_fx);
        if (next_fx == min_fx && *vx < 0.0) || (next_fx == max_fx && *vx > 0.0) {
            *vx = 0.0;
        }

        let mut next_fy =
            (f64::from(prev_foot.y) + f64::from(*vy) * f64::from(phys_dt)).round() as i32;
        if *vy < 0.0 && next_fy <= min_fy {
            next_fy = min_fy;
            *vy = 0.0;
        } else if next_fy < min_fy {
            next_fy = min_fy;
        }

        if *vy >= 0.0 {
            let next_foot = Point::new(next_fx, next_fy);
            let hit = ctx
                .terrain
                .sweep_landing(prev_foot, next_foot)
                .or_else(|| (next_fy >= wf.y).then_some((wf.clamp_x(next_fx), wf)));
            if let Some((x_cross, platform)) = hit {
                let land_foot = Point::new(platform.clamp_x(x_cross), platform.y);
                let land_win = clamp_point(
                    foot_to_win(land_foot, &ctx.window, s),
                    &ctx.work,
                    &ctx.window,
                );
                let imp = geom::landing_impact(*vy, s);
                let drop_height_logical =
                    (i64::from(land_win.y) - i64::from(*start_y)).max(0) as f32 / s;
                if drop_height_logical > HIGH_DROP_LOGICAL_PX {
                    self.last_embarrassed_at = Some(now);
                }
                let struggled = *from_struggle;
                *vx = 0.0;
                *vy = 0.0;
                *landing_ms = Some(0);
                *impact = imp;
                return (
                    TickOutput {
                        move_to: Some(land_win),
                        landed: Some(LandingEvent {
                            impact: imp,
                            drop_height_logical,
                            from_struggle: struggled,
                            surface: platform.id,
                        }),
                    },
                    StepOutcome::Continue,
                );
            }
        }

        let next_win = clamp_point(
            foot_to_win(Point::new(next_fx, next_fy), &ctx.window, s),
            &ctx.work,
            &ctx.window,
        );
        let moved = (next_win != prev_win).then_some(next_win);
        (
            TickOutput {
                move_to: moved,
                landed: None,
            },
            StepOutcome::Continue,
        )
    }
}
