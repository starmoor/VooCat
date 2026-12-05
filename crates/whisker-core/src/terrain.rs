//! 窗口地形与单向平台管线：坐标换算、自顶向下水平区间减法遮挡、稳定门控、下落吸附扫描与单跳/多跳跳跃规划。
//! 全程使用虚拟桌面物理像素与 `MonoMs` 单调时钟，不碰 OS；`WorkFloor` 永远保留且严格满足 `clamp_point` 边界约束。
//! 子模块导航：基础类型与坐标换算见 `terrain/types.rs`，平台构建与窗口几何辅助见 `terrain/build.rs`，抛物线求解见 `terrain/arc.rs`，包络/门控/扫描与单跳候选见 `terrain/query.rs`，避障与跳下边缘重映射见 `terrain/obstacle.rs`，多跳路由见 `terrain/path.rs`，边界单测见 `terrain/tests.rs`。

use crate::{
    geom::{Point, Rect, safe_scale},
    perceive::WindowInfo,
    time::MonoMs,
};

#[derive(Debug, Clone, Copy)]
struct WindowMeta {
    id: SurfaceId,
    rect: Rect,
    /// 稳定门控锚点：仅在偏离超过 `STABLE_TOL_PX * scale` 重置 `stable_since` 时更新，防止 100ms 慢拖漂移绕过门控。
    stable_anchor: Rect,
    /// `occluders[..occ_end]` 为最近一次慢通道中严格位于该窗之上的遮挡窗。
    occ_end: usize,
    stable_since: MonoMs,
}

/// 当前工作区的单向平台地形图（含遮挡历史与稳定门控表）。
#[derive(Debug, Clone, Default)]
pub struct TerrainMap {
    area_idx: usize,
    area: Rect,
    window: Rect,
    scale: f32,
    revision: u64,
    platforms: Vec<Platform>,
    occluders: Vec<Rect>,
    window_meta: Vec<WindowMeta>,
}

impl TerrainMap {
    /// 构建仅含 `WorkFloor` 的初始地形图。
    pub fn new(area_idx: usize, area: Rect, window: Rect, scale: f32) -> Self {
        let mut map = Self {
            scale: safe_scale(scale),
            ..Self::default()
        };
        map.rebuild(area_idx, area, window, scale, &[], MonoMs(0));
        map
    }

    pub fn area_idx(&self) -> usize {
        self.area_idx
    }

    pub fn area(&self) -> Rect {
        self.area
    }

    pub fn window(&self) -> Rect {
        self.window
    }

    pub fn scale(&self) -> f32 {
        safe_scale(self.scale)
    }

    pub fn platforms(&self) -> &[Platform] {
        &self.platforms
    }

    /// 地形结构或遮挡窗口发生变更时的单调版本号，供路径规划缓存失效判定。
    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub(crate) fn bump_revision(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }

    pub fn work_floor(&self) -> Platform {
        self.platforms
            .iter()
            .copied()
            .find(|p| p.id.is_work_floor())
            .unwrap_or_else(|| make_work_floor(self.area_idx, self.area, self.window, self.scale()))
    }

    /// 查找指定 `SurfaceId` 的最近 `foot_x` 平台段（用于同一窗口拆成多段时）。
    pub fn find_platform(&self, id: SurfaceId, foot_x: i32) -> Option<Platform> {
        self.platforms
            .iter()
            .copied()
            .filter(|p| p.id == id)
            .min_by_key(|p| {
                if p.contains_x(foot_x) {
                    (0i64, p.seg)
                } else {
                    let dl = (i64::from(p.safe_l) - i64::from(foot_x)).abs();
                    let dr = (i64::from(p.safe_r) - i64::from(foot_x)).abs();
                    (dl.min(dr), p.seg)
                }
            })
    }

    /// 查找指定 `SurfaceId` 在最近一次快照/快通道更新中的原始矩形。
    pub fn window_rect_of(&self, id: SurfaceId) -> Option<Rect> {
        self.window_meta.iter().find(|m| m.id == id).map(|m| m.rect)
    }

    /// 判断某窗口在最近一次慢通道中是否存在位于其上方的遮挡窗（不限当前是否相交）。
    pub fn has_above_occluders(&self, id: SurfaceId) -> bool {
        self.window_meta
            .iter()
            .find(|m| m.id == id)
            .is_some_and(|m| m.occ_end > 0)
    }

    /// 清空稳定历史、遮挡缓存与旧窗口平台（仅保留 `WorkFloor`，跨屏切换时调用）。
    pub fn clear_history(&mut self) {
        self.window_meta.clear();
        self.occluders.clear();
        self.platforms.retain(|p| p.id.is_work_floor());
        self.bump_revision();
    }

    /// 仅移除指定窗口在当前地形中的平台段，保留 `occluders` 与 `WorkFloor`（防遮挡失撑时误露出下方隐藏窗）。
    pub fn clear_window_segments(&mut self, id: SurfaceId) {
        if !id.is_work_floor() {
            let before = self.platforms.len();
            self.platforms.retain(|p| p.id != id);
            if self.platforms.len() != before {
                self.bump_revision();
            }
        }
    }

    /// 按显式 Z 序（自顶向下）重建当前工作区的单向平台表。
    /// `windows` 为空（或 `window_terrain == false`）时仅保留 `WorkFloor`。
    pub fn rebuild(
        &mut self,
        area_idx: usize,
        area: Rect,
        window: Rect,
        scale: f32,
        windows: &[WindowInfo],
        now: MonoMs,
    ) {
        let s = safe_scale(scale);
        if area_idx != self.area_idx {
            self.window_meta.clear();
        }
        let prev_meta = std::mem::take(&mut self.window_meta);
        self.area_idx = area_idx;
        self.area = area;
        self.window = window;
        self.scale = s;
        self.platforms.clear();
        self.occluders.clear();

        let geom = BuildGeom::new(area, window, s);
        let tol = i64::from(scale_px(STABLE_TOL_PX, s));
        let mut seg_buf = Vec::with_capacity(MAX_SEGMENTS_PER_WINDOW);

        for w in windows_before_backdrop(windows, area, s) {
            if self.occluders.len() >= MAX_WINDOWS {
                break;
            }
            if w.minimized || w.fullscreen || !rect_intersects(w.rect, area) {
                continue;
            }
            let id = SurfaceId::WindowTop {
                id: w.id,
                pid: w.pid,
            };
            if self.window_meta.iter().any(|m| m.id == id) {
                continue;
            }
            let prev = prev_meta
                .iter()
                .find(|m| m.id == id)
                .map(|m| (m.stable_anchor, m.stable_since));
            let (stable_anchor, stable_since) = next_stability(prev, w.rect, tol, now);
            let occ_end = self.occluders.len();
            self.window_meta.push(WindowMeta {
                id,
                rect: w.rect,
                stable_anchor,
                occ_end,
                stable_since,
            });
            let remaining = (MAX_PLATFORMS - 1).saturating_sub(self.platforms.len());
            if remaining > 0 {
                seg_buf.clear();
                build_window_platforms(
                    id,
                    w.rect,
                    &self.occluders,
                    stable_since,
                    &geom,
                    &mut seg_buf,
                );
                self.platforms
                    .extend(seg_buf.iter().take(remaining).copied());
            }
            // 即使自身因顶边太高或过窄未产平台，仍遮挡下方窗口。
            self.occluders.push(w.rect);
        }

        self.platforms
            .push(make_work_floor(area_idx, area, window, s));
        self.bump_revision();
    }

    /// 快通道复用最近一次慢通道中位于 `id` 之上的遮挡窗重新裁剪其顶边。
    /// 返回 `(新平台段, 上方是否存在遮挡窗)`；未知 `id` 返回空列表。
    pub fn clip_tracked_window(&self, id: SurfaceId, rect: Rect) -> (Vec<Platform>, bool) {
        if rect.w <= 0 || rect.h <= 0 {
            return (Vec::new(), false);
        }
        let Some(meta) = self.window_meta.iter().find(|m| m.id == id) else {
            return (Vec::new(), false);
        };
        let above = &self.occluders[..meta.occ_end.min(self.occluders.len())];
        let geom = BuildGeom::new(self.area, self.window, self.scale());
        let mut out = Vec::with_capacity(MAX_SEGMENTS_PER_WINDOW);
        build_window_platforms(id, rect, above, meta.stable_since, &geom, &mut out);
        (out, !above.is_empty())
    }

    /// 快通道确认某窗口合法平移/缩放后，原位同步其 `rect`、稳定锚点、遮挡矩形与平台段。
    /// 若矩形变化，同步重裁 Z 序位于其下方的窗口平台，并确保 `WorkFloor` 恒保留且总平台数不超上限。
    pub fn apply_tracked_update(
        &mut self,
        id: SurfaceId,
        rect: Rect,
        new_segs: &[Platform],
        now: MonoMs,
    ) {
        let s = self.scale();
        let tol = i64::from(scale_px(STABLE_TOL_PX, s));
        let Some(meta_idx) = self.window_meta.iter().position(|m| m.id == id) else {
            return;
        };
        let (old_rect, occ_end, stable_since) = {
            let meta = &mut self.window_meta[meta_idx];
            let old_rect = meta.rect;
            let (anchor, since) = next_stability(
                Some((meta.stable_anchor, meta.stable_since)),
                rect,
                tol,
                now,
            );
            meta.stable_anchor = anchor;
            meta.stable_since = since;
            meta.rect = rect;
            (old_rect, meta.occ_end, since)
        };
        if let Some(occ) = self.occluders.get_mut(occ_end) {
            *occ = rect;
        }
        let rect_changed = rect != old_rect;
        let work_floor = self.work_floor();
        let mut before = Vec::new();
        let mut after = Vec::new();
        for p in self.platforms.drain(..) {
            if p.id.is_work_floor() || p.id == id {
                continue;
            }
            let Some(p_idx) = self.window_meta.iter().position(|m| m.id == p.id) else {
                continue;
            };
            if p_idx < meta_idx {
                before.push(p);
            } else if !rect_changed {
                after.push(p);
            }
        }
        let mut id_segs: Vec<Platform> = new_segs
            .iter()
            .copied()
            .filter(|p| p.id == id && p.safe_l <= p.safe_r)
            .take(MAX_SEGMENTS_PER_WINDOW)
            .map(|p| Platform { stable_since, ..p })
            .collect();
        id_segs.sort_by_key(|p| (p.raw_l, p.raw_r, p.seg));
        for (i, seg) in id_segs.iter_mut().enumerate() {
            seg.seg = i as u8;
        }
        let cap = MAX_PLATFORMS.saturating_sub(1);
        if before.len() + id_segs.len() > cap {
            before.truncate(cap.saturating_sub(id_segs.len()));
        }
        let mut after_room = cap.saturating_sub(before.len() + id_segs.len());
        if rect_changed && after_room > 0 {
            let geom = BuildGeom::new(self.area, self.window, s);
            let mut seg_buf = Vec::with_capacity(MAX_SEGMENTS_PER_WINDOW);
            for m in &self.window_meta[meta_idx + 1..] {
                if after_room == 0 {
                    break;
                }
                seg_buf.clear();
                let above = &self.occluders[..m.occ_end.min(self.occluders.len())];
                build_window_platforms(m.id, m.rect, above, m.stable_since, &geom, &mut seg_buf);
                let take = seg_buf.len().min(after_room);
                after.extend(seg_buf.iter().take(take).copied());
                after_room -= take;
            }
        } else {
            after.truncate(after_room);
        }
        self.platforms.extend(before);
        self.platforms.extend(id_segs);
        self.platforms.extend(after);
        self.platforms.push(work_floor);
        self.bump_revision();
    }
}

mod arc;
mod build;
mod obstacle;
mod path;
mod query;
mod types;
pub use arc::{FALL_G, JumpArc, solve_parabola};
pub(crate) use build::unoccluded_safe_x;
use build::{BuildGeom, build_window_platforms, make_work_floor, next_stability, rect_intersects};
pub use build::{find_floating_window, rect_covers_area, windows_before_backdrop};
pub use obstacle::{
    BODY_HALF_W, BODY_HEIGHT, BlockingWindow, DND_RADIUS, blocking_windows, dnd_blank_span,
    enclosing_blocking_window, first_blocking_window, is_jump_down_landing_clear,
    outside_jump_candidate, outside_jump_candidate_with_envelope, padded_blocker_x,
    remap_jump_candidate_with_obstacles,
};
pub use path::{
    JumpRoute, MAX_JUMP_HOPS, PlannedJumpRoute, RouteQuery, plan_jump_route_to,
    plan_jump_route_to_with_max_hops, plan_jump_routes, plan_jump_routes_with_max_hops,
    reachable_remapped_jumps,
};
pub use query::{
    JumpEnvelope, USE_FIXED_DEV_ENVELOPE, classify_jump, classify_jump_with_envelope, is_contiguous,
};

pub use types::*;

#[cfg(test)]
mod tests;
