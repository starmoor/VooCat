//! 地形与跳跃管线的基础常量、坐标换算函数与核心数据结构。

use crate::{
    geom::{Point, Rect, floor_y, safe_scale},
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
/// 判定窗口铺满当前工作区作为背景墙时的允许内缩容差（逻辑像素，兼容 DWM 扩展边框与 DPI 舍入）。
pub const BACKDROP_COVER_TOL_PX: f32 = 2.0;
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

/// 1-hop 跳跃可达包络（逻辑像素；默认可从地面一跳够到约 3/4 屏高窗口并安全跳回地面）。
pub const JUMP_UP_MAX_Y: f32 = 800.0;
pub const JUMP_UP_MAX_DX: f32 = 260.0;
pub const HOP_MIN_DX: f32 = 32.0;
pub const HOP_MAX_DX: f32 = 320.0;
pub const JUMP_DOWN_MAX_Y: f32 = 1000.0;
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
