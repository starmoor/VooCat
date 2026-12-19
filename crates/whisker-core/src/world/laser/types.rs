//! 激光红点逗猫状态机常量、阶段枚举、只读视觉快照与内部状态结构。

use super::*;

/// 单次逗猫会话累计扑击次数上限，达到后优雅退出并休息或满足踩奶。
pub const LASER_MAX_POUNCES: u8 = 5;
/// 单次逗猫会话最大持续时长（毫秒）。
pub const LASER_MAX_DURATION_MS: u64 = 45_000;
/// 伏低潜行进入蓄力扭屁股的最短铺垫时长（毫秒）。
pub const LASER_STALK_MIN_MS: u64 = 240;
/// 光标停稳后触发蓄力扑击的静止时长（毫秒）。
pub const LASER_STALK_STILL_TRIGGER_MS: u64 = 220;
/// 视作近距可直接进入蓄力扑击的逻辑像素距离。
pub const LASER_STALK_NEAR_PX: f32 = 170.0;
/// 蓄力扭屁股持续时长（毫秒）。
pub const LASER_WIGGLE_MS: u64 = 320;
/// 扑击落地后的喘息冷却时长（毫秒）。
pub const LASER_COOLDOWN_MS: u64 = 650;
/// 扑击落地尘土特效衰减总时长（毫秒）。
pub const LASER_DUST_MS: u64 = 450;
/// 红点短拖尾保留的最大点数。
pub const LASER_TRAIL_MAX: usize = 8;
/// 视作红点静止的移动容差（逻辑像素）。
pub(super) const LASER_DOT_STILL_EPS_PX: f32 = 8.0;
/// 记录新拖尾采样点的最小位移（逻辑像素）。
pub(super) const LASER_TRAIL_MIN_STEP_PX: f32 = 2.0;
/// 触发疲劳收尾的疲劳值阈值。
pub(super) const LASER_FATIGUE_STOP: f32 = 78.0;
/// 收尾时偏好踩奶而非打哈欠休息的疲劳上限。
pub(super) const LASER_KNEAD_MAX_FATIGUE: f32 = 72.0;

/// 激光红点逗猫状态机阶段。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LaserPhase {
    Inactive,
    /// 伏低潜行：锁定红点方向、瞳孔放大，远距时缓慢靠近。
    Stalk,
    /// 蓄力扭屁股：压低身姿高频摆动准备扑击。
    Wiggle,
    /// 扑击追踪：执行真实水平位移扑击。
    Pounce,
    /// 扑后喘息冷却：短暂停顿后再进入下一轮潜行或收尾。
    Cooldown,
}

impl LaserPhase {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Inactive => "inactive",
            Self::Stalk => "stalk",
            Self::Wiggle => "wiggle",
            Self::Pounce => "pounce",
            Self::Cooldown => "cooldown",
        }
    }
}

/// 红点短拖尾的单个逻辑坐标采样点。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LaserTrailPoint {
    pub x: f32,
    pub y: f32,
    /// 归一化残影强度（`0.0..=1.0`）。
    pub alpha: f32,
}

/// 最近一次扑击落地的尘土特效参数（供渲染层绘制）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LaserDustFx {
    /// 落点逻辑 X 坐标。
    pub x: f32,
    /// 落点逻辑 Y 坐标。
    pub y: f32,
    /// 归一化衰减进度（`0.0` 刚落地 → `1.0` 消散完毕）。
    pub decay: f32,
    /// 落地冲击强度（`0.0..=1.0`）。
    pub impact: f32,
    /// 本次扑击是否命中红点。
    pub hit: bool,
}

/// 供渲染层与控制面直连的只读激光逗猫视觉状态快照。
#[derive(Debug, Clone, PartialEq)]
pub struct LaserVisualState {
    pub active: bool,
    pub phase: LaserPhase,
    /// 红点当前逻辑坐标（未激活或光标不在工作区内时为 `None`）。
    pub dot: Option<(f32, f32)>,
    /// 红点短拖尾点列（从旧到新，最多 `LASER_TRAIL_MAX` 个点）。
    pub trail: Vec<LaserTrailPoint>,
    /// 最近扑击落地尘土位置与衰减进度。
    pub landing_dust: Option<LaserDustFx>,
    /// 本次会话累计扑击次数。
    pub pounce_count: u8,
    /// 本次会话累计命中次数。
    pub hit_count: u8,
    /// 本次会话累计扑空次数。
    pub miss_count: u8,
    /// 剩余体力比例（`0.0..=1.0`）。
    pub stamina: f32,
    /// 最近一次扑击命中结果（`Some(true)` 命中，`Some(false)` 扑空）。
    pub last_pounce_hit: Option<bool>,
}

/// `World` 内部持有的激光逗猫状态（仅驻留内存，不写入 `Snapshot`）。
#[derive(Debug, Clone)]
pub(in crate::world) struct LaserState {
    pub(super) active: bool,
    pub(super) phase: LaserPhase,
    pub(super) phase_ms: u64,
    pub(super) elapsed_ms: u64,
    pub(super) dot_phys: Option<Point>,
    pub(super) dot_logical: Option<(f32, f32)>,
    pub(super) last_dot_phys: Option<Point>,
    pub(super) dot_still_ms: u64,
    pub(super) trail: Vec<LaserTrailPoint>,
    pub(super) landing_dust: Option<LaserDustFx>,
    pub(super) dust_ms: u64,
    pub(super) pounce_count: u8,
    pub(super) hit_count: u8,
    pub(super) miss_count: u8,
    pub(super) last_pounce_hit: Option<bool>,
    pub(super) outcome_recorded: bool,
    pub(super) owns_look: bool,
}

impl LaserState {
    pub(in crate::world) fn new() -> Self {
        Self {
            active: false,
            phase: LaserPhase::Inactive,
            phase_ms: 0,
            elapsed_ms: 0,
            dot_phys: None,
            dot_logical: None,
            last_dot_phys: None,
            dot_still_ms: 0,
            trail: Vec::with_capacity(LASER_TRAIL_MAX),
            landing_dust: None,
            dust_ms: 0,
            pounce_count: 0,
            hit_count: 0,
            miss_count: 0,
            last_pounce_hit: None,
            outcome_recorded: false,
            owns_look: false,
        }
    }

    pub(in crate::world) fn is_active(&self) -> bool {
        self.active
    }

    pub(in crate::world) fn is_animating(&self) -> bool {
        self.active || self.landing_dust.is_some()
    }

    pub(super) fn stamina_ratio(&self, fatigue: f32) -> f32 {
        let count_rem = 1.0 - (f32::from(self.pounce_count) / f32::from(LASER_MAX_POUNCES));
        let time_rem = 1.0 - (self.elapsed_ms as f32 / LASER_MAX_DURATION_MS as f32);
        let fatigue_rem = 1.0 - (fatigue / LASER_FATIGUE_STOP);
        count_rem.min(time_rem).min(fatigue_rem).clamp(0.0, 1.0)
    }

    pub(super) fn reset_session(&mut self, clear_dust: bool) {
        self.active = false;
        self.phase = LaserPhase::Inactive;
        self.phase_ms = 0;
        self.elapsed_ms = 0;
        self.dot_phys = None;
        self.dot_logical = None;
        self.last_dot_phys = None;
        self.dot_still_ms = 0;
        self.trail.clear();
        self.outcome_recorded = false;
        self.owns_look = false;
        if clear_dust {
            self.landing_dust = None;
            self.dust_ms = 0;
        }
    }
}
