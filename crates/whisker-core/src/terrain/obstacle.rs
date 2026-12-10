//! 地面窗口障碍检测、免打扰空白活动带计算与窗外起跳/跳下边缘候选重映射。
//! 子模块导航：跳下避障与候选重映射 `jump_remap`。

mod jump_remap;

pub use jump_remap::{is_jump_down_landing_clear, remap_jump_candidate_with_obstacles};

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

/// 收集背景墙之前、与当前工作区地面猫身体竖直带重叠的可见悬浮窗口（直接读取感知快照，不依赖 `window_terrain`）。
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
    let mut seen = 0usize;
    for w in windows_before_backdrop(windows, area, s) {
        if seen >= MAX_WINDOWS {
            break;
        }
        if w.minimized || w.fullscreen || !rect_intersects(w.rect, area) {
            continue;
        }
        seen += 1;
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

/// 判断 `foot_x` 是否严格落在某个障碍窗外扩区间 `(left, right)` 内（贴边停住不算被包裹）。
/// 多窗重叠时按最宽窗口优先（同宽再按左边界与窗口 ID）确定性选取，避免依赖输入顺序。
pub fn enclosing_blocking_window(
    blockers: &[BlockingWindow],
    foot_x: i32,
    scale: f32,
) -> Option<BlockingWindow> {
    let s = safe_scale(scale);
    blockers
        .iter()
        .copied()
        .filter(|b| {
            let (l, r) = padded_blocker_x(b.rect, s);
            foot_x > l && foot_x < r
        })
        .max_by_key(|b| {
            let (wid, pid) = match b.id {
                SurfaceId::WindowTop { id, pid } => (id, pid),
                _ => (0, 0),
            };
            (
                b.rect.w,
                std::cmp::Reverse(b.rect.x),
                std::cmp::Reverse(wid),
                std::cmp::Reverse(pid),
            )
        })
}

/// 查找从 `from_foot_x` 水平移向 `to_foot_x` 时最先碰到的障碍窗及其贴边停驻 `foot_x`。
pub fn first_blocking_window(
    blockers: &[BlockingWindow],
    from_foot_x: i32,
    to_foot_x: i32,
    scale: f32,
    ignore: Option<SurfaceId>,
) -> Option<(BlockingWindow, i32)> {
    if from_foot_x == to_foot_x {
        return None;
    }
    let s = safe_scale(scale);
    let moving_right = to_foot_x > from_foot_x;
    let mut best: Option<(BlockingWindow, i32)> = None;
    for &b in blockers {
        if ignore == Some(b.id) {
            continue;
        }
        let (l, r) = padded_blocker_x(b.rect, s);
        if moving_right {
            if from_foot_x <= l && to_foot_x > l && best.is_none_or(|(_, stop)| l < stop) {
                best = Some((b, l));
            }
        } else if from_foot_x >= r && to_foot_x < r && best.is_none_or(|(_, stop)| r > stop) {
            best = Some((b, r));
        }
    }
    best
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

/// 使用默认固定包络，仅从 `cur_foot_x` 所在一侧规划 `WorkFloor -> blocker` 的窗外起跳候选。
pub fn outside_jump_candidate(
    terrain: &TerrainMap,
    blockers: &[BlockingWindow],
    blocker: BlockingWindow,
    cur_foot_x: i32,
    now: MonoMs,
    require_stable: bool,
) -> Option<JumpCandidate> {
    outside_jump_candidate_with_envelope(
        terrain,
        blockers,
        blocker,
        cur_foot_x,
        now,
        require_stable,
        JumpEnvelope::DEV_FIXED,
    )
}

/// 仅从 `cur_foot_x` 所在一侧规划 `WorkFloor -> blocker` 的窗外起跳 1-hop `JumpUp` 候选。
/// 确保起跳点位于 `blocker` 外扩边界之外、未被其他障碍窗包裹、助跑路径不被其他窗阻挡，且抛物线与净空均合法。
pub fn outside_jump_candidate_with_envelope(
    terrain: &TerrainMap,
    blockers: &[BlockingWindow],
    blocker: BlockingWindow,
    cur_foot_x: i32,
    now: MonoMs,
    require_stable: bool,
    env: JumpEnvelope,
) -> Option<JumpCandidate> {
    let cur = terrain.work_floor();
    let s = terrain.scale();
    let sf = f64::from(s);
    let (pad_l, pad_r) = padded_blocker_x(blocker.rect, s);
    let from_left = if cur_foot_x <= pad_l {
        true
    } else if cur_foot_x >= pad_r {
        false
    } else {
        return None;
    };

    let (tx_lo, tx_hi) = if from_left {
        (cur.safe_l, cur.safe_r.min(pad_l))
    } else {
        (cur.safe_l.max(pad_r), cur.safe_r)
    };
    if tx_lo > tx_hi {
        return None;
    }

    let mut takeoff_x = if from_left { tx_hi } else { tx_lo };
    if let Some((_, stop)) =
        first_blocking_window(blockers, cur_foot_x, takeoff_x, s, Some(blocker.id))
    {
        takeoff_x = stop.clamp(tx_lo, tx_hi);
    }
    if enclosing_blocking_window(blockers, takeoff_x, s).is_some() {
        return None;
    }
    if first_blocking_window(blockers, cur_foot_x, takeoff_x, s, Some(blocker.id)).is_some() {
        return None;
    }

    let min_apex_y = terrain.area().y.saturating_add(foot_off_y(s));
    let mut best: Option<(i64, JumpCandidate)> = None;
    for &dst in terrain.platforms() {
        if dst.id != blocker.id || !terrain.is_jump_target_allowed(&dst, now, require_stable) {
            continue;
        }
        if dst.y <= cur.y && cur.y <= min_apex_y {
            continue;
        }
        let land_x = dst.clamp_x(takeoff_x);
        let dx = (i64::from(land_x) - i64::from(takeoff_x)).abs() as f64 / sf;
        let up = (i64::from(cur.y) - i64::from(dst.y)) as f64 / sf;
        if classify_jump_with_envelope(dx, up, false, false, env) != Some(JumpKind::JumpUp) {
            continue;
        }
        if solve_parabola(
            Point::new(takeoff_x, cur.y),
            Point::new(land_x, dst.y),
            terrain.area().y,
            s,
        )
        .is_none()
        {
            continue;
        }
        let dist = (i64::from(land_x) - i64::from(takeoff_x)).abs();
        let cand = JumpCandidate {
            kind: JumpKind::JumpUp,
            target: dst.id,
            target_seg: dst.seg,
            takeoff_x,
            land_x,
            land_y: dst.y,
        };
        if best.is_none_or(|(d, _)| dist < d) {
            best = Some((dist, cand));
        }
    }
    best.map(|(_, c)| c)
}
