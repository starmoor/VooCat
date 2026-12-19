//! 动作运行时状态：类型安全负载、定长动作计划、单槽待办请求与冷却账本。
//! 子模块导航：活动动作与定长计划 `action`；冷却账本与运行器 `cooldown`。

mod action;
mod cooldown;
pub use action::{ActionPlan, ActionRequest, ActiveAction, PlanStep};
pub use cooldown::{ActionRunner, CooldownBook, StepOutcome};

use crate::{
    geom::Point,
    mind::FlavorReason,
    terrain::{JumpKind, SurfaceId},
};

/// 动作计划的固定最大步数，零堆分配（容纳最多 4 跳连续路线及回窝睡眠尾步）。
pub const MAX_PLAN_STEPS: usize = 12;
/// 外部 `Perform` 待办请求的默认存活时长（毫秒）。
pub const PENDING_REQUEST_TTL_MS: u64 = 2000;
/// `Flavor` 台词全局冷却（45 秒）。
pub const FLAVOR_GLOBAL_COOLDOWN_MS: u64 = 45_000;
/// `Flavor` 台词默认展示时长（毫秒）。
pub const FLAVOR_SPEECH_MS: u64 = 3_200;

/// 动作或微动作附带的插曲台词触发配置。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpeechCue {
    pub reason: FlavorReason,
    pub chance: f32,
    pub cooldown_ms: u64,
}

/// 行走目的：区分自主散步、回窝睡觉、靠近跳跃起跳点与调试探头接近窗缘。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WalkPurpose {
    Wander,
    Nest,
    JumpApproach,
    PeekApproach,
}

/// 计划步骤失败时的处理策略。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StepFail {
    #[default]
    Abort,
    Skip,
}

/// 理毛样式：抹脸舔爪或竖起后腿舔毛。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroomStyle {
    FacePaw,
    HindLeg,
}

/// 跳跃三阶段生命周期：蓄力、飞行、落地缓冲。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JumpPhase {
    Anticipation,
    Flight,
    Landing,
}

/// 跳跃计划目标（坐标均为脚底物理像素）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JumpPlan {
    pub kind: JumpKind,
    pub target: SurfaceId,
    pub target_seg: u8,
    pub takeoff_x: i32,
    pub land_foot: Point,
}

pub use crate::terrain::JumpArc;

/// 跳跃运行时负载，由 `ActionPayload::Jump` 持有。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct JumpState {
    pub plan: JumpPlan,
    pub phase: JumpPhase,
    pub phase_ms: u64,
    pub phase_dur_ms: u64,
    pub arc: Option<JumpArc>,
    pub takeoff_surface: SurfaceId,
}

impl JumpState {
    /// 构造尚未进入蓄力计时的跳跃计划负载。
    pub const fn planned(plan: JumpPlan, takeoff_surface: SurfaceId) -> Self {
        Self {
            plan,
            phase: JumpPhase::Anticipation,
            phase_ms: 0,
            phase_dur_ms: 0,
            arc: None,
            takeoff_surface,
        }
    }
}

/// 扑跃三阶段生命周期：低伏蓄力扭屁股、腾空前扑、落地压扁缓冲。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PouncePhase {
    Anticipation,
    Flight,
    Landing,
}

/// 扑跃运行时物理负载，由 `ActionPayload::Pounce` 持有。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PounceState {
    pub phase: PouncePhase,
    pub phase_ms: u64,
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    pub min_x: i32,
    pub max_x: i32,
    pub ground_y: i32,
    pub surface: SurfaceId,
    pub impact: f32,
    /// 逗猫激光点等显式扑击目标坐标（物理像素）；`None` 表示沿用默认光标扑击语义。
    pub target: Option<Point>,
    /// 触地瞬间判定出的命中结果（供 `Landing` 结束与 `World` 反馈共享）。
    pub hit: Option<bool>,
}

/// 扑击落地后的结果快照（供 `World` 写入落地尘土特效与命中/扑空反馈）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PounceOutcome {
    pub at: crate::time::MonoMs,
    pub hit: bool,
    /// 猫爪触地物理坐标。
    pub paw: Point,
    pub impact: f32,
    /// 本次扑击是否源自显式目标（如激光红点）。
    pub targeted: bool,
}

/// 探头依附的边缘类型：普通悬浮窗边缘或显示器工作区左/右屏幕边缘。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PeekAnchor {
    Window(SurfaceId),
    /// 依附于显示器工作区左缘（`left = true`，猫朝右探出）或右缘（`left = false`，猫朝左探出）。
    ScreenEdge {
        left: bool,
    },
}

/// 躲在窗口后或屏幕边缘探头偷看的运行时负载，由 `ActionPayload::Peek` 持有。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PeekState {
    pub anchor: PeekAnchor,
    pub edge_x: i32,
    pub from_left: bool,
    pub retreat_win_x: i32,
    pub peek_win_x: i32,
    pub elapsed_ms: u64,
    pub duration_ms: u64,
}

/// 落地瞬间回传给 `World` 的冲击、支撑面与上下文（用于绑定支撑、触发 950ms 扬尘与 `Flavor` 台词）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LandingEvent {
    pub impact: f32,
    pub drop_height_logical: f32,
    pub from_struggle: bool,
    pub surface: SurfaceId,
}

/// `BehaviorState::tick` 单拍输出：窗口新位置与落地事件。
#[derive(Debug, Clone, Copy, Default)]
pub struct TickOutput {
    pub move_to: Option<Point>,
    pub landed: Option<LandingEvent>,
}

/// 与当前主行为强绑定的运行期负载，切换行为时自动销毁旧状态。
#[derive(Debug, Clone, Default)]
pub enum ActionPayload {
    #[default]
    None,
    Walk {
        target: Point,
        purpose: WalkPurpose,
        rem: [f32; 2],
    },
    Peer {
        id: String,
        last_head: Point,
    },
    Groom {
        style: GroomStyle,
    },
    /// 起始时刻统一复用 `ActiveAction::started`，不重复存 `grabbed_at`。
    Held {
        struggled: bool,
    },
    /// `vx`/`vy` 单位为物理像素/秒；`landing_ms` 仅控 180ms 压扁缓冲。
    Drop {
        vx: f32,
        vy: f32,
        start_y: i32,
        from_struggle: bool,
        landing_ms: Option<u64>,
        impact: f32,
    },
    Jump(JumpState),
    Peek(PeekState),
    Pounce(PounceState),
}

impl ActionPayload {
    /// 构造带零亚像素余数的行走负载。
    pub const fn walk(target: Point, purpose: WalkPurpose) -> Self {
        Self::Walk {
            target,
            purpose,
            rem: [0.0, 0.0],
        }
    }
}
