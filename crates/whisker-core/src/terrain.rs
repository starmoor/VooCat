//! 窗口地形与单向平台管线：坐标换算、自顶向下水平区间减法遮挡、稳定门控、下落吸附扫描与单跳/多跳跳跃规划。
//! 全程使用虚拟桌面物理像素与 `MonoMs` 单调时钟，不碰 OS；`WorkFloor` 永远保留且严格满足 `clamp_point` 边界约束。
//! 子模块导航：包络/门控/扫描与单跳候选见 `terrain/query.rs`，避障与跳下边缘重映射见 `terrain/obstacle.rs`，多跳路由见 `terrain/path.rs`，边界单测见 `terrain/tests.rs`。

use crate::{
    geom::{Point, Rect, floor_y, safe_scale},
    perceive::WindowInfo,
    time::MonoMs,
};

/// 猫脚底相对 `192×288` 窗口顶边的逻辑偏移（`CAT_TOP 96 + GROUND 150`）。
pub const FOOT_Y: f32 = 246.0;
/// 脚掌半宽（逻辑像素），防止半只脚悬空站窗角。
pub const FOOT_HALF_W: f32 = 28.0;
/// 平台成为合法落点的最小可用 `foot_x` 跨度（逻辑像素）。
pub const MIN_WALK_SPAN: f32 = 40.0;
/// 窗顶与 `WorkFloor` 的最小区分高度（逻辑像素）。
pub const MIN_STEP_HEIGHT: f32 = 24.0;
/// 自主跳跃目标窗顶上方预留的最小拱高净空（逻辑像素）。
pub const APEX_CLEARANCE: f32 = 16.0;
/// 单次地形重建处理的最多可见顶层窗口数。
pub const MAX_WINDOWS: usize = 64;
/// 单个窗口被遮挡拆分后最多保留的可见段数。
pub const MAX_SEGMENTS_PER_WINDOW: usize = 8;
/// `TerrainMap` 最多保留的平台总数（始终含 1 条 `WorkFloor`）。
pub const MAX_PLATFORMS: usize = 64;
/// 自主跳跃目标要求的最小稳定驻留时长（毫秒）；`Drop` 不受此限制。
pub const SURFACE_STABLE_MS: u64 = 1200;
/// 判定窗口未发生抖动的矩形容差（逻辑像素）。
pub const STABLE_TOL_PX: f32 = 6.0;
/// 支撑丢失宽限时长（毫秒），需配合 `COYOTE_LOST_MIN_MISSES` 共同触发 `Drop`。
pub const COYOTE_LOST_MS: u64 = 240;
/// 触发支撑丢失所需的最小连续丢失次数。
pub const COYOTE_LOST_MIN_MISSES: u8 = 2;
/// `tracked_window()` 非空时快通道单窗查询周期（毫秒）。
pub const FAST_POLL_MS: u64 = 100;
/// 单拍窗口位移超过该阈值视为瞬移（如 Aero Snap/跨屏），不拖走猫。
pub const TELEPORT_GUARD_PX: f32 = 400.0;
/// 进入 `Drop` 时的瞬时吸附上下容差（逻辑像素）。
pub const SNAP_ABOVE_PX: f32 = 4.0;
pub const SNAP_BELOW_PX: f32 = 2.0;

/// 1-hop 跳跃可达包络（逻辑像素）。
pub const JUMP_UP_MAX_Y: f32 = 280.0;
pub const JUMP_UP_MAX_DX: f32 = 260.0;
pub const HOP_MIN_DX: f32 = 32.0;
pub const HOP_MAX_DX: f32 = 320.0;
pub const JUMP_DOWN_MAX_Y: f32 = 520.0;
pub const JUMP_DOWN_MAX_DX: f32 = 320.0;
/// 自主跳跃落点随机偏移半径（逻辑像素）。
pub const JUMP_LAND_JITTER: f32 = 40.0;
/// 视为已在起跳点的水平容差（逻辑像素）。
pub const JUMP_APPROACH_TOL: f32 = 6.0;

/// 逻辑像素按归一化缩放换算为物理像素整数。
pub fn scale_px(logical: f32, scale: f32) -> i32 {
    (f64::from(logical) * f64::from(safe_scale(scale))).round() as i32
}

/// 脚底相对宠物窗口顶边的物理像素偏移。
pub fn foot_off_y(scale: f32) -> i32 {
    scale_px(FOOT_Y, scale)
}

/// 宠物窗口水平中心相对左边的物理像素偏移（与奇数宽度 `clamp_point` 对齐）。
pub const fn half_win_w(window: &Rect) -> i32 {
    let w = if window.w > 0 { window.w } else { 0 };
    w / 2
}

/// 窗口左上角转脚底物理像素坐标。
pub fn win_to_foot(win: Point, window: &Rect, scale: f32) -> Point {
    Point::new(
        win.x.saturating_add(half_win_w(window)),
        win.y.saturating_add(foot_off_y(scale)),
    )
}

/// 脚底物理像素坐标转窗口左上角坐标。
pub fn foot_to_win(foot: Point, window: &Rect, scale: f32) -> Point {
    Point::new(
        foot.x.saturating_sub(half_win_w(window)),
        foot.y.saturating_sub(foot_off_y(scale)),
    )
}

/// 严格对应 `clamp_point` 水平安全带的 `[min_foot_x, max_foot_x]` 闭区间。
pub fn foot_x_bounds(area: &Rect, window: &Rect) -> (i32, i32) {
    let w = window.w.max(0);
    let hw = w / 2;
    let min_fx = area.x.saturating_add(hw);
    let max_fx = area
        .right()
        .saturating_sub(w)
        .max(area.x)
        .saturating_add(hw);
    (min_fx, max_fx)
}

/// 当前工作区虚拟地面线 `WorkFloor` 的脚底纵坐标（与既有 `floor_y` 站立视觉严格一致）。
pub fn work_floor_foot_y(area: &Rect, window: &Rect, scale: f32) -> i32 {
    floor_y(area, window).saturating_add(foot_off_y(scale))
}

/// 支撑面唯一标识。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SurfaceId {
    /// 对应 `Event::Layout.areas` 的下标（空表时为 0）。
    WorkFloor(usize),
    /// `id` 为平台窗口句柄整数；`pid` 用于防 Windows HWND 回收复用误认。
    WindowTop { id: u64, pid: u32 },
}

impl SurfaceId {
    pub const fn window_id(self) -> Option<u64> {
        match self {
            SurfaceId::WorkFloor(_) => None,
            SurfaceId::WindowTop { id, .. } => Some(id),
        }
    }

    pub const fn is_work_floor(self) -> bool {
        matches!(self, SurfaceId::WorkFloor(_))
    }
}

/// 单条可站立/可着陆的水平单向平台段。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Platform {
    pub id: SurfaceId,
    /// 同一窗口被遮挡拆成多段时的稳定子序号（从左到右 `0..MAX_SEGMENTS_PER_WINDOW`）。
    pub seg: u8,
    /// 脚底落点纵坐标（物理像素）。
    pub y: i32,
    /// 经过脚掌内缩与 `clamp_point` 交集后的合法 `foot_x` 闭区间。
    pub safe_l: i32,
    pub safe_r: i32,
    /// 原始可见窗口顶边（用于调试与随窗相对偏移参考）。
    pub raw_l: i32,
    pub raw_r: i32,
    /// 该 `SurfaceId` 最近一次未发生超阈抖动的起始时刻（`MonoMs`）。
    pub stable_since: MonoMs,
}

impl Platform {
    pub fn width(self) -> i32 {
        self.safe_r.saturating_sub(self.safe_l)
    }

    pub fn clamp_x(self, foot_x: i32) -> i32 {
        foot_x.clamp(self.safe_l, self.safe_r.max(self.safe_l))
    }

    pub const fn contains_x(self, foot_x: i32) -> bool {
        foot_x >= self.safe_l && foot_x <= self.safe_r
    }
}

/// 快通道单窗查询返回的瞬时窗口状态；由 `whisker-platform::info` 直接 `pub use`。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TrackedWindow {
    pub id: u64,
    pub pid: u32,
    /// `DWMWA_EXTENDED_FRAME_BOUNDS` 回退 `GetWindowRect`（物理像素）。
    pub rect: Rect,
    pub visible: bool,
    pub minimized: bool,
    pub cloaked: bool,
}

/// 支撑丢失原因：快通道仅能清除 `MissingOrMoved`，绝不能清除 `Occluded`。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LostReason {
    MissingOrMoved,
    Occluded,
}

/// 1-hop 跳跃分类。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JumpKind {
    JumpUp,
    HopAcross,
    JumpDown,
}

/// 可达的 1-hop 跳跃候选（坐标均为脚底物理像素）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JumpCandidate {
    pub kind: JumpKind,
    pub target: SurfaceId,
    pub target_seg: u8,
    pub takeoff_x: i32,
    pub land_x: i32,
    pub land_y: i32,
}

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

#[derive(Debug, Clone, Copy)]
struct BuildGeom {
    area_top_stand: i32,
    area_bottom_limit: i32,
    min_fx: i32,
    max_fx: i32,
    foot_half: i32,
    min_span: i32,
}

impl BuildGeom {
    fn new(area: Rect, window: Rect, scale: f32) -> Self {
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

        for w in windows {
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

fn make_work_floor(area_idx: usize, area: Rect, window: Rect, scale: f32) -> Platform {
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

fn build_window_platforms(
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

fn next_stability(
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

mod arc;
mod obstacle;
mod path;
mod query;
pub use arc::{FALL_G, JumpArc, solve_parabola};
pub use obstacle::{
    BODY_HALF_W, BODY_HEIGHT, BlockingWindow, DND_RADIUS, blocking_windows, dnd_blank_span,
    enclosing_blocking_window, first_blocking_window, is_jump_down_landing_clear,
    outside_jump_candidate, outside_jump_candidate_with_envelope, padded_blocker_x,
    remap_jump_candidate_with_obstacles,
};
pub use path::{
    JumpRoute, MAX_JUMP_HOPS, PlannedJumpRoute, plan_jump_route_to,
    plan_jump_route_to_with_max_hops, plan_jump_routes, plan_jump_routes_with_max_hops,
    reachable_remapped_jumps,
};
pub use query::{
    JumpEnvelope, USE_FIXED_DEV_ENVELOPE, classify_jump, classify_jump_with_envelope, is_contiguous,
};

#[cfg(test)]
mod tests;
