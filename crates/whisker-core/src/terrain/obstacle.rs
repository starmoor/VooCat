//! 地面窗口障碍检测、免打扰空白活动带计算与窗外起跳/跳下边缘候选重映射。

use super::*;

/// 猫站立时用于横向避障的紧凑身体半宽（逻辑像素，非 192×288 透明整窗）。
pub const BODY_HALF_W: f32 = 34.0;
/// 猫站立时用于纵向重叠判定的身体高度（逻辑像素）。
pub const BODY_HEIGHT: f32 = 82.0;
/// 免打扰模式下围绕锚点左右活动的最大半径（逻辑像素）。
pub const DND_RADIUS: f32 = 130.0;

/// 会阻挡地面水平移动的可见顶层窗口。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BlockingWindow {
    pub id: SurfaceId,
    pub rect: Rect,
}

/// 收集与当前工作区地面猫身体竖直带重叠的可见非全屏顶层窗口（直接读取感知快照，不依赖 `window_terrain`）。
pub fn blocking_windows(
    windows: &[WindowInfo],
    area: Rect,
    window: Rect,
    scale: f32,
) -> Vec<BlockingWindow> {
    let s = safe_scale(scale);
    let wf_y = work_floor_foot_y(&area, &window, s);
    let body_top = wf_y.saturating_sub(scale_px(BODY_HEIGHT, s));
    let min_top = wf_y.saturating_sub(scale_px(MIN_STEP_HEIGHT, s));
    let mut out = Vec::new();
    for w in windows.iter().take(MAX_WINDOWS) {
        if w.minimized || w.fullscreen || !rect_intersects(w.rect, area) {
            continue;
        }
        if w.rect.y > min_top || w.rect.y >= wf_y || w.rect.bottom() <= body_top {
            continue;
        }
        let id = SurfaceId::WindowTop {
            id: w.id,
            pid: w.pid,
        };
        if out.iter().any(|b: &BlockingWindow| b.id == id) {
            continue;
        }
        out.push(BlockingWindow { id, rect: w.rect });
    }
    out
}

/// 返回窗口左右各外扩 `BODY_HALF_W * scale` 后的禁止 `foot_x` 边界 `(left_stop, right_stop)`。
pub fn padded_blocker_x(rect: Rect, scale: f32) -> (i32, i32) {
    let pad = scale_px(BODY_HALF_W, safe_scale(scale));
    (rect.x.saturating_sub(pad), rect.right().saturating_add(pad))
}

/// 计算免打扰模式下围绕 `anchor_foot_x` 的连续空白 `foot_x` 闭区间；
/// 若锚点位于障碍窗内部或剩余空白不足 `MIN_WALK_SPAN * scale`，返回 `None`（原地待机）。
pub fn dnd_blank_span(
    anchor_foot_x: i32,
    blockers: &[BlockingWindow],
    area: Rect,
    window: Rect,
    scale: f32,
) -> Option<(i32, i32)> {
    let s = safe_scale(scale);
    let (min_fx, max_fx) = foot_x_bounds(&area, &window);
    let anchor = anchor_foot_x.clamp(min_fx, max_fx);
    let rad = scale_px(DND_RADIUS, s);
    let mut lo = anchor.saturating_sub(rad).max(min_fx);
    let mut hi = anchor.saturating_add(rad).min(max_fx);
    for &b in blockers {
        let (l, r) = padded_blocker_x(b.rect, s);
        if anchor > l && anchor < r {
            return None;
        }
        if r <= anchor {
            lo = lo.max(r);
        }
        if l >= anchor {
            hi = hi.min(l);
        }
    }
    if hi.saturating_sub(lo) < scale_px(MIN_WALK_SPAN, s) {
        None
    } else {
        Some((lo, hi))
    }
}
