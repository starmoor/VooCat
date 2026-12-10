//! 跳跃落点避障、跳下安全区间裁剪与单跳候选重映射。

use super::super::*;
use super::{
    BODY_HEIGHT, BlockingWindow, blocking_windows, enclosing_blocking_window,
    outside_jump_candidate_with_envelope, padded_blocker_x,
};

/// 收集背景墙之前、在 `foot_y` 高度着陆时会与猫身体竖直带重叠的可见悬浮窗口。
/// 当 `cur_id` 为窗顶且未被背景墙遮挡时始终将其自身纳入（防止从悬空窗中间直接往下跳穿窗体），并优先使用 `terrain` 中的实时矩形。
fn blocking_windows_at_y(
    terrain: &TerrainMap,
    windows: &[WindowInfo],
    foot_y: i32,
    cur_id: SurfaceId,
    dst_id: SurfaceId,
) -> Vec<BlockingWindow> {
    let area = terrain.area();
    let s = terrain.scale();
    let body_top = foot_y.saturating_sub(scale_px(BODY_HEIGHT, s));
    let min_top = foot_y.saturating_sub(scale_px(MIN_STEP_HEIGHT, s));
    let front = windows_before_backdrop(windows, area, s);
    let hidden = &windows[front.len()..];
    let mut out = Vec::new();
    let mut saw_cur = false;
    let mut seen = 0usize;
    for w in front {
        if seen >= MAX_WINDOWS {
            break;
        }
        if w.minimized || w.fullscreen {
            continue;
        }
        let id = SurfaceId::WindowTop {
            id: w.id,
            pid: w.pid,
        };
        let is_cur = !cur_id.is_work_floor() && id == cur_id;
        let rect = if is_cur {
            saw_cur = true;
            terrain.window_rect_of(id).unwrap_or(w.rect)
        } else {
            w.rect
        };
        if rect_covers_area(rect, area, s) {
            break;
        }
        if !rect_intersects(rect, area) {
            continue;
        }
        seen += 1;
        if !dst_id.is_work_floor() && id == dst_id {
            continue;
        }
        if !is_cur && (rect.y > min_top || rect.y >= foot_y || rect.bottom() <= body_top) {
            continue;
        }
        if out.iter().any(|b: &BlockingWindow| b.id == id) {
            continue;
        }
        out.push(BlockingWindow { id, rect });
    }
    let cur_hidden = match cur_id {
        SurfaceId::WindowTop { id, pid } => hidden.iter().any(|w| w.id == id && w.pid == pid),
        _ => false,
    };
    if !cur_id.is_work_floor()
        && !saw_cur
        && !cur_hidden
        && let Some(rect) = terrain.window_rect_of(cur_id)
        && !rect_covers_area(rect, area, s)
        && rect_intersects(rect, area)
        && !out.iter().any(|b| b.id == cur_id)
    {
        out.push(BlockingWindow { id: cur_id, rect });
    }
    out
}

/// 从闭区间集合中减去开区间 `(cut_l, cut_r)`，保留刚好贴边的 `cut_l` 与 `cut_r` 合法落点。
fn subtract_open_interval(intervals: &mut Vec<(i32, i32)>, cut_l: i32, cut_r: i32) {
    if cut_r <= cut_l {
        return;
    }
    let mut next = Vec::with_capacity(intervals.len() + 1);
    for (l, r) in intervals.drain(..) {
        if cut_r <= l || cut_l >= r {
            next.push((l, r));
        } else {
            if l <= cut_l {
                next.push((l, cut_l));
            }
            if cut_r <= r {
                next.push((cut_r, r));
            }
        }
    }
    *intervals = next;
}

/// 判断从 `cur` 跳下到 `dst` 的 `foot_x` 是否严格避开起跳窗与目标高度处的障碍窗内部。
pub fn is_jump_down_landing_clear(
    terrain: &TerrainMap,
    windows: &[WindowInfo],
    cur: &Platform,
    dst: &Platform,
    foot_x: i32,
) -> bool {
    if !dst.contains_x(foot_x) {
        return false;
    }
    let blockers = blocking_windows_at_y(terrain, windows, dst.y, cur.id, dst.id);
    enclosing_blocking_window(&blockers, foot_x, terrain.scale()).is_none()
}

/// 将 `cur -> dst` 的 `JumpDown` 重映射为从窗口边缘跳向窗外安全空地的候选，避开起跳窗与更低高度的障碍窗。
fn outside_jump_down_candidate(
    terrain: &TerrainMap,
    windows: &[WindowInfo],
    cur: &Platform,
    dst: &Platform,
    cur_foot_x: i32,
    prefer_x: Option<i32>,
    env: JumpEnvelope,
) -> Option<JumpCandidate> {
    let s = terrain.scale();
    let sf = f64::from(s);
    let blockers = blocking_windows_at_y(terrain, windows, dst.y, cur.id, dst.id);
    let mut spans = vec![(dst.safe_l, dst.safe_r)];
    for &b in &blockers {
        let (pl, pr) = padded_blocker_x(b.rect, s);
        subtract_open_interval(&mut spans, pl, pr);
        if spans.is_empty() {
            return None;
        }
    }
    let mut best: Option<((i64, i64, i64, i64), JumpCandidate)> = None;
    for (fl, fr) in spans {
        let dst_sub = Platform {
            safe_l: fl,
            safe_r: fr,
            ..*dst
        };
        let Some((tx, lx, kind)) =
            query::pick_jump_pair_with_envelope(cur, &dst_sub, cur_foot_x, prefer_x, sf, env)
        else {
            continue;
        };
        if kind != JumpKind::JumpDown {
            continue;
        }
        let lo = tx.min(lx);
        let hi = tx.max(lx);
        if blockers.iter().any(|b| {
            b.id != cur.id
                && b.id != dst.id
                && b.rect.y < cur.y
                && b.rect.right() > lo
                && b.rect.x < hi
        }) {
            continue;
        }
        if solve_parabola(
            Point::new(tx, cur.y),
            Point::new(lx, dst.y),
            terrain.area().y,
            s,
        )
        .is_none()
        {
            continue;
        }
        let key = match prefer_x {
            Some(px) => (
                (i64::from(lx) - i64::from(px)).abs(),
                (i64::from(tx) - i64::from(cur_foot_x)).abs(),
                (i64::from(lx) - i64::from(tx)).abs(),
                i64::from(tx),
            ),
            None => (
                0,
                (i64::from(tx) - i64::from(cur_foot_x)).abs(),
                (i64::from(lx) - i64::from(tx)).abs(),
                i64::from(tx),
            ),
        };
        let cand = JumpCandidate {
            kind,
            target: dst.id,
            target_seg: dst.seg,
            takeoff_x: tx,
            land_x: lx,
            land_y: dst.y,
        };
        if best.is_none_or(|(k, _)| key < k) {
            best = Some((key, cand));
        }
    }
    best.map(|(_, c)| c)
}

/// 统一按窗口障碍约束重映射单跳候选：地面跳上窗改为窗外起跳，跳下改为从窗缘落到窗外安全区。
pub fn remap_jump_candidate_with_obstacles(
    q: RouteQuery<'_>,
    cand: JumpCandidate,
    prefer_x: Option<i32>,
) -> Option<JumpCandidate> {
    let s = q.terrain.scale();
    if q.cur.id.is_work_floor() && !cand.target.is_work_floor() {
        let blockers = blocking_windows(q.windows, q.terrain.area(), q.terrain.window(), s);
        let Some(blocker) = blockers.iter().copied().find(|b| b.id == cand.target) else {
            return Some(cand);
        };
        if enclosing_blocking_window(&blockers, q.cur_foot_x, s)
            .is_some_and(|enc| enc.id == blocker.id)
        {
            return Some(cand);
        }
        return outside_jump_candidate_with_envelope(
            q.terrain,
            &blockers,
            blocker,
            q.cur_foot_x,
            q.now,
            q.require_stable,
            q.env,
        );
    }
    if cand.kind == JumpKind::JumpDown {
        let dst = q
            .terrain
            .platforms()
            .iter()
            .copied()
            .find(|p| p.id == cand.target && p.seg == cand.target_seg)?;
        return outside_jump_down_candidate(
            q.terrain,
            q.windows,
            &q.cur,
            &dst,
            q.cur_foot_x,
            prefer_x,
            q.env,
        );
    }
    Some(cand)
}
