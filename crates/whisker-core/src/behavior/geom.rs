//! 行为层的平滑插值、步态周期、头部坐标、同伴距离与活动范围几何辅助函数。

use super::*;

/// 把外部传入的缩放系数规范到安全正值区间，避免 `NaN`/零值导致除零或无穷大。
pub(crate) fn safe_scale(scale: f32) -> f32 {
    if scale.is_finite() && scale > 0.0 {
        scale.max(0.25)
    } else {
        1.0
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
pub(super) fn within_nuzzle_range(pos: Point, peer: &PeerCat, scale: f32) -> bool {
    let scale = safe_scale(scale);
    (i64::from(peer.pos.x) - i64::from(pos.x)).abs() as f32 <= PEER_NUZZLE_RANGE * scale
        && (i64::from(peer.pos.y) - i64::from(pos.y)).abs() as f32 <= PEER_NUZZLE_RANGE_Y * scale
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

/// 一块屏上默认的窝：右下角往里留一点边，窗口整个在屏内。换屏时窝搬到这里。
pub fn home_nest(area: &Rect, window: &Rect) -> Point {
    const MARGIN: i32 = 24;
    let x = area
        .right()
        .saturating_sub(window.w)
        .saturating_sub(MARGIN)
        .max(area.x);
    let y = area
        .bottom()
        .saturating_sub(window.h)
        .saturating_sub(MARGIN)
        .max(area.y);
    Point::new(x, y)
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
