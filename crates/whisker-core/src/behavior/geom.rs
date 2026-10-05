//! 行为层的平滑插值、步态周期、头部坐标、同伴距离与活动范围几何辅助函数。

use super::*;

/// 把外部传入的缩放系数规范到安全正值区间，避免 `NaN`/零值或超大值导致除零与溢出。
pub(crate) fn safe_scale(scale: f32) -> f32 {
    if scale.is_finite() && scale > 0.0 {
        scale.clamp(0.25, 16.0)
    } else {
        1.0
    }
}

/// 把猫自身局部水平视线（`+` 朝前、`-` 朝尾）折算为 `Pose::gaze_x` 约定的坐标系。
/// 与 `RigPose::from_pose` 对齐：朝左且未竖腿舔毛时 `Pose::gaze_x` 按屏幕坐标解释并会取反。
pub(super) fn local_to_pose_gaze_x(local_x: f32, flip: bool, hind_antenna: f32) -> f32 {
    if flip && hind_antenna <= 0.15 {
        -local_x
    } else {
        local_x
    }
}

pub(super) fn smoothstep(t: f32) -> f32 {
    let x = t.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// 四拍自然猫步：对角步态带柔和弧线抬爪，重心轻微起伏。
pub(super) fn walk_cycle(pose: &mut Pose, phase: f32, amp: f32, lift: f32) {
    let a = phase.sin();
    let b = (phase + PI).sin();
    let a_lift = (phase.cos()).max(0.0);
    let b_lift = ((phase + PI).cos()).max(0.0);
    pose.leg_dx = [a * amp, b * amp, b * amp * 0.92, a * amp * 0.92];
    pose.leg_lift = [
        a_lift * lift,
        b_lift * lift,
        b_lift * lift * 0.85,
        a_lift * lift * 0.85,
    ];
    pose.body_dy = -(phase * 2.0).sin().abs() * 1.8;
}

/// 头在屏幕上的横坐标。朝左时整只猫镜像，头在窗口的另一侧。
pub(super) fn head_x(ctx: &Context, facing_left: bool, head: (f32, f32)) -> i32 {
    let offset = if facing_left {
        SCENE_WIDTH - head.0
    } else {
        head.0
    };
    ctx.window
        .x
        .saturating_add((offset * safe_scale(ctx.scale)) as i32)
}

pub(super) fn head_y(ctx: &Context, head: (f32, f32)) -> i32 {
    ctx.window
        .y
        .saturating_add(((CAT_TOP + head.1) * safe_scale(ctx.scale)) as i32)
}

/// 两只猫是否已经贴近到可以蹭蹭的二维距离内。
pub(super) fn within_nuzzle_range(pos: Point, peer_pos: Point, scale: f32) -> bool {
    let scale = safe_scale(scale);
    (i64::from(peer_pos.x) - i64::from(pos.x)).abs() as f32 <= PEER_NUZZLE_RANGE * scale
        && (i64::from(peer_pos.y) - i64::from(pos.y)).abs() as f32 <= PEER_NUZZLE_RANGE_Y * scale
}

/// 挑同一块工作区里最近且在视线范围内的同伴猫。
pub(super) fn nearest_peer<'a>(ctx: &Context<'a>) -> Option<&'a PeerCat> {
    let max_dist = PEER_DETECT_RANGE * safe_scale(ctx.scale);
    let me = ctx.window.center();
    ctx.peers
        .iter()
        .filter(|peer| ctx.work.contains(peer.head) || ctx.work.contains(peer.pos))
        .filter_map(|peer| {
            let dist = (peer.head.x as f32 - me.x as f32).hypot(peer.head.y as f32 - me.y as f32);
            (dist <= max_dist).then_some((dist, peer))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, peer)| peer)
}

/// 窗口逻辑画布的宽。
const SCENE_WIDTH: f32 = 192.0;

/// 猫的脚踩的那条线，对应窗口左上角的纵坐标。
pub fn floor_y(work: &Rect, window: &Rect) -> i32 {
    work.bottom().saturating_sub(window.h).max(work.y)
}

/// 一块屏上默认的窝：仅保留水平边距，纵坐标严格对齐 `floor_y`（避免回窝时斜向上漂浮）。
pub fn home_nest(area: &Rect, window: &Rect) -> Point {
    const MARGIN: i32 = 24;
    let x = area
        .right()
        .saturating_sub(window.w)
        .saturating_sub(MARGIN)
        .max(area.x);
    Point::new(x, floor_y(area, window))
}

/// 根据触地竖直速度（物理像素/秒）与缩放系数计算 `[0.45, 1.0]` 落地冲击强度。
pub(super) fn landing_impact(vy_phys: f32, scale: f32) -> f32 {
    let s = safe_scale(scale);
    if !vy_phys.is_finite() {
        return 0.45;
    }
    (vy_phys.abs() / (580.0 * s)).clamp(0.45, 1.0)
}

/// 返回当前支撑面对应的平台段；未绑定或为 `WorkFloor` 时返回 `WorkFloor`，
/// 非 `WorkFloor` 支撑在地形中缺失（失撑宽限期内）时返回 `None`，避免误回退到地面。
pub(super) fn try_current_platform(ctx: &Context) -> Option<crate::terrain::Platform> {
    match ctx.support {
        Some(id) if !id.is_work_floor() => {
            let foot = crate::terrain::win_to_foot(
                Point::new(ctx.window.x, ctx.window.y),
                &ctx.window,
                ctx.scale,
            );
            ctx.terrain.find_platform(id, foot.x)
        }
        _ => Some(ctx.terrain.work_floor()),
    }
}

/// 当前地面/窗顶 `Grounded` 移动的窗口左上角范围 `(min_win_x, max_win_x, win_y)`。
/// 失撑宽限期内窗顶支撑缺失时原地冻结，防止斜向下走到 `WorkFloor`；免打扰在地面时限制在 `dnd_span`。
pub(super) fn grounded_bounds(ctx: &Context) -> (i32, i32, i32) {
    let hw = crate::terrain::half_win_w(&ctx.window);
    if ctx.support.is_some_and(|id| !id.is_work_floor()) {
        let Some(p) = try_current_platform(ctx) else {
            return (ctx.window.x, ctx.window.x, ctx.window.y);
        };
        let min_x = p.safe_l.saturating_sub(hw);
        let max_x = p.safe_r.saturating_sub(hw).max(min_x);
        let y = p.y.saturating_sub(crate::terrain::foot_off_y(ctx.scale));
        return (min_x, max_x, y);
    }
    let fy = floor_y(&ctx.work, &ctx.window);
    let max_x = ctx
        .work
        .right()
        .saturating_sub(ctx.window.w.max(0))
        .max(ctx.work.x);
    if ctx.do_not_disturb {
        return match ctx.dnd_span {
            Some((lo, hi)) => {
                let min_w = lo.saturating_sub(hw).clamp(ctx.work.x, max_x);
                let max_w = hi.saturating_sub(hw).clamp(min_w, max_x);
                (min_w, max_w, fy)
            }
            None => {
                let x = ctx.window.x.clamp(ctx.work.x, max_x);
                (x, x, fy)
            }
        };
    }
    (ctx.work.x, max_x, fy)
}

/// 把行走目标夹进当前支撑面；站在窗顶或免打扰地面时锁定水平安全带与纵坐标，常规地面保持整屏夹取。
pub(super) fn clamp_walk_target(pos: Point, ctx: &Context) -> Point {
    if ctx.support.is_some_and(|s| !s.is_work_floor()) || ctx.do_not_disturb {
        let (min_x, max_x, y) = grounded_bounds(ctx);
        clamp_point(
            Point::new(pos.x.clamp(min_x, max_x), y),
            &ctx.work,
            &ctx.window,
        )
    } else {
        clamp_point(pos, &ctx.work, &ctx.window)
    }
}

/// 把窗口左上角夹进可活动范围。
pub fn clamp_point(pos: Point, work: &Rect, window: &Rect) -> Point {
    let max_x = work.right().saturating_sub(window.w).max(work.x);
    let max_y = work.bottom().saturating_sub(window.h).max(work.y);
    Point::new(pos.x.clamp(work.x, max_x), pos.y.clamp(work.y, max_y))
}

/// 朝目标走一步。到了返回真。
pub(super) fn step_toward(from: Point, to: Point, max_step: f32) -> (Point, bool) {
    if !max_step.is_finite() || max_step <= 0.0 {
        return (from, from == to);
    }
    let dx = to.x as f32 - from.x as f32;
    let dy = to.y as f32 - from.y as f32;
    let dist = dx.hypot(dy);
    if dist <= max_step || dist == 0.0 {
        return (to, true);
    }
    (
        Point::new(
            (from.x as f32 + dx / dist * max_step).round() as i32,
            (from.y as f32 + dy / dist * max_step).round() as i32,
        ),
        false,
    )
}

/// 带亚像素余数累积的步进，避免低缩放或极短 `dt` 下每拍 `< 0.5px` 永远舍入为 0。
pub(super) fn step_toward_accum(
    from: Point,
    to: Point,
    max_step: f32,
    rem: &mut [f32; 2],
) -> (Point, bool) {
    if !max_step.is_finite() || max_step <= 0.0 {
        return (from, from == to);
    }
    if !rem[0].is_finite() {
        rem[0] = 0.0;
    }
    if !rem[1].is_finite() {
        rem[1] = 0.0;
    }
    let dx = (i64::from(to.x) - i64::from(from.x)) as f32;
    let dy = (i64::from(to.y) - i64::from(from.y)) as f32;
    if dx * rem[0] < 0.0 {
        rem[0] = 0.0;
    }
    if dy * rem[1] < 0.0 {
        rem[1] = 0.0;
    }
    let dist = dx.hypot(dy);
    if dist <= max_step || dist == 0.0 {
        *rem = [0.0, 0.0];
        return (to, true);
    }
    let fx = dx / dist * max_step + rem[0];
    let fy = dy / dist * max_step + rem[1];
    let ix = fx.trunc();
    let iy = fy.trunc();
    rem[0] = fx - ix;
    rem[1] = fy - iy;
    let next = Point::new(
        from.x
            .saturating_add(ix as i32)
            .clamp(from.x.min(to.x), from.x.max(to.x)),
        from.y
            .saturating_add(iy as i32)
            .clamp(from.y.min(to.y), from.y.max(to.y)),
    );
    let done = next == to;
    if done {
        *rem = [0.0, 0.0];
    }
    (next, done)
}
