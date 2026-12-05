//! 地形平台构建与窗口几何辅助：区间减法遮挡、稳定锚点判定与背景墙过滤。

use crate::{
    geom::{Rect, floor_y, safe_scale},
    perceive::WindowInfo,
    time::MonoMs,
};

use super::{
    BACKDROP_COVER_TOL_PX, FOOT_HALF_W, MAX_SEGMENTS_PER_WINDOW, MIN_STEP_HEIGHT, MIN_WALK_SPAN,
    Platform, SurfaceId, foot_off_y, foot_x_bounds, scale_px, work_floor_foot_y,
};

#[derive(Debug, Clone, Copy)]
pub(super) struct BuildGeom {
    pub(super) area_top_stand: i32,
    pub(super) area_bottom_limit: i32,
    pub(super) min_fx: i32,
    pub(super) max_fx: i32,
    pub(super) foot_half: i32,
    pub(super) min_span: i32,
}

impl BuildGeom {
    pub(super) fn new(area: Rect, window: Rect, scale: f32) -> Self {
        let foot_off = foot_off_y(scale);
        let wf_y = floor_y(&area, &window).saturating_add(foot_off);
        let (min_fx, max_fx) = foot_x_bounds(&area, &window);
        Self {
            area_top_stand: area.y.saturating_add(foot_off),
            area_bottom_limit: wf_y.saturating_sub(scale_px(MIN_STEP_HEIGHT, scale)),
            min_fx,
            max_fx,
            foot_half: scale_px(FOOT_HALF_W, scale),
            min_span: scale_px(MIN_WALK_SPAN, scale),
        }
    }
}

pub(super) fn make_work_floor(area_idx: usize, area: Rect, window: Rect, scale: f32) -> Platform {
    let (safe_l, safe_r) = foot_x_bounds(&area, &window);
    Platform {
        id: SurfaceId::WorkFloor(area_idx),
        seg: 0,
        y: work_floor_foot_y(&area, &window, scale),
        safe_l,
        safe_r,
        raw_l: area.x,
        raw_r: area.right(),
        stable_since: MonoMs(0),
    }
}

pub(super) fn build_window_platforms(
    id: SurfaceId,
    rect: Rect,
    occluders: &[Rect],
    stable_since: MonoMs,
    geom: &BuildGeom,
    out: &mut Vec<Platform>,
) {
    let y = rect.y;
    if y < geom.area_top_stand || y > geom.area_bottom_limit {
        return;
    }
    let mut intervals = vec![(rect.x, rect.right())];
    for occ in occluders {
        if occ.y <= y && occ.bottom() > y {
            subtract_interval(&mut intervals, occ.x, occ.right());
            if intervals.is_empty() {
                return;
            }
        }
    }
    let mut kept: Vec<(i32, i32, i32, i32)> = Vec::new();
    for (raw_l, raw_r) in intervals {
        let safe_l = raw_l.saturating_add(geom.foot_half).max(geom.min_fx);
        let safe_r = raw_r.saturating_sub(geom.foot_half).min(geom.max_fx);
        if safe_r.saturating_sub(safe_l) >= geom.min_span {
            kept.push((raw_l, raw_r, safe_l, safe_r));
        }
    }
    if kept.len() > MAX_SEGMENTS_PER_WINDOW {
        kept.sort_by(|a, b| {
            b.3.saturating_sub(b.2)
                .cmp(&a.3.saturating_sub(a.2))
                .then_with(|| a.0.cmp(&b.0))
        });
        kept.truncate(MAX_SEGMENTS_PER_WINDOW);
    }
    kept.sort_by_key(|&(raw_l, raw_r, _, _)| (raw_l, raw_r));
    for (idx, (raw_l, raw_r, safe_l, safe_r)) in kept.into_iter().enumerate() {
        out.push(Platform {
            id,
            seg: idx as u8,
            y,
            safe_l,
            safe_r,
            raw_l,
            raw_r,
            stable_since,
        });
    }
}

fn subtract_interval(intervals: &mut Vec<(i32, i32)>, cut_l: i32, cut_r: i32) {
    if cut_r <= cut_l {
        return;
    }
    let mut next = Vec::with_capacity(intervals.len() + 1);
    for (l, r) in intervals.drain(..) {
        if cut_r <= l || cut_l >= r {
            next.push((l, r));
        } else {
            if l < cut_l {
                next.push((l, cut_l));
            }
            if cut_r < r {
                next.push((cut_r, r));
            }
        }
    }
    *intervals = next;
}

pub(super) fn next_stability(
    prev: Option<(Rect, MonoMs)>,
    rect: Rect,
    tol: i64,
    now: MonoMs,
) -> (Rect, MonoMs) {
    match prev {
        Some((anchor, since)) if rect_within_tol(anchor, rect, tol) => (anchor, since),
        _ => (rect, now),
    }
}

pub(super) fn rect_intersects(a: Rect, b: Rect) -> bool {
    a.w > 0
        && a.h > 0
        && b.w > 0
        && b.h > 0
        && a.x < b.right()
        && a.right() > b.x
        && a.y < b.bottom()
        && a.bottom() > b.y
}

/// 判断窗口是否铺满当前工作区 `area`（允许最多 `BACKDROP_COVER_TOL_PX` 逻辑像素内缩）。
pub fn rect_covers_area(rect: Rect, area: Rect, scale: f32) -> bool {
    if rect.w <= 0 || rect.h <= 0 || area.w <= 0 || area.h <= 0 {
        return false;
    }
    let tol = i64::from(scale_px(BACKDROP_COVER_TOL_PX, safe_scale(scale)).max(0));
    let tol_x = tol.min(i64::from(area.w) / 4);
    let tol_y = tol.min(i64::from(area.h) / 4);
    let (rl, rt) = (i64::from(rect.x), i64::from(rect.y));
    let (al, at) = (i64::from(area.x), i64::from(area.y));
    rl <= al + tol_x
        && rt <= at + tol_y
        && rl + i64::from(rect.w) >= al + i64::from(area.w) - tol_x
        && rt + i64::from(rect.h) >= at + i64::from(area.h) - tol_y
}

/// 按前到后 Z 序截取位于当前工作区首个“背景墙”（铺满 `area` 的未最小化窗口）之前的窗口切片。
pub fn windows_before_backdrop(windows: &[WindowInfo], area: Rect, scale: f32) -> &[WindowInfo] {
    let s = safe_scale(scale);
    let end = windows
        .iter()
        .position(|w| !w.minimized && rect_covers_area(w.rect, area, s))
        .unwrap_or(windows.len());
    &windows[..end]
}

/// 在当前工作区背景墙之前的可见非全屏悬浮窗中查找指定 `(id, pid)` 窗口。
pub fn find_floating_window(
    windows: &[WindowInfo],
    id: u64,
    pid: u32,
    area: Rect,
    scale: f32,
) -> Option<&WindowInfo> {
    windows_before_backdrop(windows, area, scale)
        .iter()
        .find(|w| {
            w.id == id
                && w.pid == pid
                && !w.minimized
                && !w.fullscreen
                && rect_intersects(w.rect, area)
        })
}

fn rect_within_tol(a: Rect, b: Rect, tol: i64) -> bool {
    (i64::from(a.x) - i64::from(b.x)).abs() <= tol
        && (i64::from(a.y) - i64::from(b.y)).abs() <= tol
        && (i64::from(a.w) - i64::from(b.w)).abs() <= tol
        && (i64::from(a.h) - i64::from(b.h)).abs() <= tol
}

/// 计算窗口顶边在无任何遮挡时、经脚掌内缩与 `clamp_point` 交集后的 `[safe_l, safe_r]`。
pub(crate) fn unoccluded_safe_x(rect: Rect, area: Rect, window: Rect, scale: f32) -> (i32, i32) {
    let geom = BuildGeom::new(area, window, safe_scale(scale));
    (
        rect.x.saturating_add(geom.foot_half).max(geom.min_fx),
        rect.right().saturating_sub(geom.foot_half).min(geom.max_fx),
    )
}
