//! 跳跃起跳校验与中断下落辅助：目标容差计算、包络校验、顶点高度与 `Drop` 转入。

use crate::terrain::{
    JumpKind, Platform, classify_jump_with_envelope, foot_off_y, is_contiguous, scale_px,
    win_to_foot,
};

use super::super::{geom::try_current_platform, *};

pub(super) const JUMP_SNAP_TOL_PX: f32 = 24.0;

pub(super) fn target_delta(p: Platform, land_foot: Point) -> (i64, i64) {
    let cx = p.clamp_x(land_foot.x);
    (
        (i64::from(cx) - i64::from(land_foot.x)).abs(),
        (i64::from(p.y) - i64::from(land_foot.y)).abs(),
    )
}

/// 校验起跳面未变且未失效、目标仍在贴合容差内、实际起落点满足 1-hop 包络且抛物线有解。
pub(in super::super) fn validate_jump_launch(
    ctx: &Context,
    state: &JumpState,
) -> Option<(Platform, Point, Point, JumpArc)> {
    let cur = try_current_platform(ctx)?;
    if cur.id != state.takeoff_surface {
        return None;
    }
    let s = safe_scale(ctx.scale);
    let snap_tol = i64::from(scale_px(JUMP_SNAP_TOL_PX, s));
    let dst = ctx
        .terrain
        .find_platform(state.plan.target, state.plan.land_foot.x)?;
    let (dx, dy) = target_delta(dst, state.plan.land_foot);
    if dx > snap_tol || dy > snap_tol {
        return None;
    }
    let cur_foot = win_to_foot(Point::new(ctx.window.x, ctx.window.y), &ctx.window, s);
    let land_foot = Point::new(dst.clamp_x(state.plan.land_foot.x), dst.y);
    let same_surface = dst.id == cur.id;
    let contiguous = is_contiguous(cur, dst);
    let dx_log = (i64::from(land_foot.x) - i64::from(cur_foot.x)).abs() as f64 / f64::from(s);
    let up_log = (i64::from(cur_foot.y) - i64::from(land_foot.y)) as f64 / f64::from(s);
    let env = obstacle::jump_envelope(ctx);
    let kind = classify_jump_with_envelope(dx_log, up_log, same_surface, contiguous, env)?;
    if kind == JumpKind::JumpDown
        && !obstacle::is_jump_down_landing_clear(&cur, &dst, land_foot.x, ctx)
    {
        return None;
    }
    let arc = solve_parabola(cur_foot, land_foot, ctx.work.y, s)?;
    Some((dst, cur_foot, land_foot, arc))
}

pub(super) fn apex_window_y(arc: JumpArc, scale: f32) -> i32 {
    (arc.apex_y - f64::from(foot_off_y(scale)))
        .round()
        .clamp(f64::from(i32::MIN), f64::from(i32::MAX)) as i32
}

pub(super) fn abort_to_drop(
    vx: f32,
    vy: f32,
    max_speed: f32,
    start_y: i32,
    move_to: Option<Point>,
) -> (TickOutput, StepOutcome) {
    let clamp_v = |v: f32| {
        if v.is_finite() {
            v.clamp(-max_speed, max_speed)
        } else {
            0.0
        }
    };
    let step = PlanStep::new(
        Behavior::Drop,
        ActionPayload::Drop {
            vx: clamp_v(vx),
            vy: clamp_v(vy),
            start_y,
            from_struggle: false,
            landing_ms: None,
            impact: 0.0,
        },
        StepFail::Abort,
    );
    (
        TickOutput {
            move_to,
            landed: None,
        },
        StepOutcome::Transition(step),
    )
}
