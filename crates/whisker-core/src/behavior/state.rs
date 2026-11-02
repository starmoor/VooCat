//! 动作运行时状态：类型安全负载、定长动作计划、单槽待办请求与冷却账本。

use crate::{
    geom::Point,
    mind::{FLAVOR_COUNT, FlavorReason},
    terrain::{JumpKind, SurfaceId},
    time::MonoMs,
};

use super::{
    Behavior,
    micro::{MICRO_COUNT, MICRO_GROUP_COUNT, MicroGroup, MicroId},
    spec::{BEHAVIOR_COUNT, Priority, SupportReq},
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

/// 当前正在执行的主动作实例。
#[derive(Debug, Clone)]
pub struct ActiveAction {
    pub behavior: Behavior,
    /// `DragStart` 等无 `MonoMs` 事件在首拍前可为 `None`，首次推进时补填。
    pub started: Option<MonoMs>,
    pub deadline: Option<MonoMs>,
    pub phase: f32,
    pub on_fail: StepFail,
    pub payload: ActionPayload,
}

impl ActiveAction {
    /// 构造尚未首拍锚定的发呆动作，避免进程启动于大 `MonoMs` 时首拍立刻过期。
    pub fn idle_unstarted() -> Self {
        Self {
            behavior: Behavior::Idle,
            started: None,
            deadline: None,
            phase: 0.0,
            on_fail: StepFail::Abort,
            payload: ActionPayload::None,
        }
    }

    pub fn idle(now: MonoMs, deadline: MonoMs) -> Self {
        Self {
            behavior: Behavior::Idle,
            started: Some(now),
            deadline: Some(deadline),
            phase: 0.0,
            on_fail: StepFail::Abort,
            payload: ActionPayload::None,
        }
    }

    /// 结合运行时负载的有效优先级（回窝行走提升至 `Routine`）。
    pub fn effective_priority(&self) -> Priority {
        if self.is_walking_to_nest() {
            Priority::Routine
        } else {
            self.behavior.spec().priority
        }
    }

    /// 当前动作是否依赖脚下支撑面（`Jump`/`Pounce` 仅蓄力与落地缓冲依赖，`Drop` 仅落地缓冲依赖）。
    pub fn requires_support(&self) -> bool {
        match &self.payload {
            ActionPayload::Jump(j) => {
                matches!(j.phase, JumpPhase::Anticipation | JumpPhase::Landing)
            }
            ActionPayload::Pounce(p) => {
                matches!(p.phase, PouncePhase::Anticipation | PouncePhase::Landing)
            }
            ActionPayload::Drop { landing_ms, .. } => landing_ms.is_some(),
            _ => self.behavior.spec().support == SupportReq::GroundedOnly,
        }
    }

    /// 已播放毫秒数；未补填起始时刻或时钟倒退时返回 0。
    pub fn elapsed_ms(&self, now: MonoMs) -> u64 {
        self.started
            .map_or(0, |start| now.0.saturating_sub(start.0))
    }

    /// 若 `started` 为 `None` 则补填为当前时刻；未设截止的初始发呆同步锚定 `IDLE_MIN_MS`。
    pub fn ensure_started(&mut self, now: MonoMs) {
        if self.started.is_none() {
            self.started = Some(now);
            if self.behavior == Behavior::Idle && self.deadline.is_none() {
                self.deadline = Some(MonoMs(now.0.saturating_add(super::IDLE_MIN_MS)));
            }
        }
    }

    /// 是否已到截止时刻。
    pub fn is_expired(&self, now: MonoMs) -> bool {
        self.deadline.is_some_and(|until| now >= until)
    }

    /// 是否为回窝行走。
    pub fn is_walking_to_nest(&self) -> bool {
        matches!(
            (&self.behavior, &self.payload),
            (
                Behavior::Walk,
                ActionPayload::Walk {
                    purpose: WalkPurpose::Nest,
                    ..
                }
            )
        )
    }

    /// 是否为起跳助跑行走。
    pub fn is_jump_approach(&self) -> bool {
        matches!(
            (&self.behavior, &self.payload),
            (
                Behavior::Walk,
                ActionPayload::Walk {
                    purpose: WalkPurpose::JumpApproach,
                    ..
                }
            )
        )
    }

    /// 正在行走时的目标点。
    pub fn walk_target(&self) -> Option<Point> {
        match self.payload {
            ActionPayload::Walk { target, .. } => Some(target),
            _ => None,
        }
    }

    /// 正在与同伴互动时的对方 id 与最近头部位置。
    pub fn peer(&self) -> Option<(&str, Point)> {
        match &self.payload {
            ActionPayload::Peer { id, last_head } => Some((id.as_str(), *last_head)),
            _ => None,
        }
    }
}

/// 动作计划中的单一步骤。
#[derive(Debug, Clone)]
pub struct PlanStep {
    pub behavior: Behavior,
    pub payload: ActionPayload,
    pub on_fail: StepFail,
}

impl PlanStep {
    pub fn new(behavior: Behavior, payload: ActionPayload, on_fail: StepFail) -> Self {
        Self {
            behavior,
            payload,
            on_fail,
        }
    }
}

/// 固定容量环形队列动作计划，满 `MAX_PLAN_STEPS` 时拒绝入队且不覆盖。
#[derive(Debug, Clone, Default)]
pub struct ActionPlan {
    slots: [Option<PlanStep>; MAX_PLAN_STEPS],
    head: usize,
    len: usize,
}

impl ActionPlan {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, step: PlanStep) -> bool {
        if self.len >= MAX_PLAN_STEPS {
            return false;
        }
        let idx = (self.head + self.len) % MAX_PLAN_STEPS;
        self.slots[idx] = Some(step);
        self.len += 1;
        true
    }

    pub fn pop(&mut self) -> Option<PlanStep> {
        if self.len == 0 {
            return None;
        }
        let step = self.slots[self.head].take();
        self.head = (self.head + 1) % MAX_PLAN_STEPS;
        self.len -= 1;
        step
    }

    pub fn clear(&mut self) {
        self.slots = Default::default();
        self.head = 0;
        self.len = 0;
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// 查看队首即将执行的步骤（不弹出）。
    pub fn peek(&self) -> Option<&PlanStep> {
        if self.len == 0 {
            None
        } else {
            self.slots[self.head].as_ref()
        }
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.len
    }

    /// 查看队尾步骤对应的行为，用于防止重复压入同一睡眠计划。
    pub fn last_behavior(&self) -> Option<Behavior> {
        if self.len == 0 {
            return None;
        }
        let idx = (self.head + self.len - 1) % MAX_PLAN_STEPS;
        self.slots[idx].as_ref().map(|step| step.behavior)
    }
}

/// 外部 `Perform` 的单槽待办请求。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ActionRequest {
    pub behavior: Behavior,
    pub expires_at: MonoMs,
}

impl ActionRequest {
    pub fn new(behavior: Behavior, now: MonoMs) -> Self {
        Self {
            behavior,
            expires_at: MonoMs(now.0.saturating_add(PENDING_REQUEST_TTL_MS)),
        }
    }

    pub fn is_expired(&self, now: MonoMs) -> bool {
        now > self.expires_at
    }
}

/// 零堆分配定长冷却账本。
#[derive(Debug, Clone)]
pub struct CooldownBook {
    action_ready: [MonoMs; BEHAVIOR_COUNT],
    action_completed: [Option<MonoMs>; BEHAVIOR_COUNT],
    micro_ready: [MonoMs; MICRO_COUNT],
    micro_group_ready: [MonoMs; MICRO_GROUP_COUNT],
    flavor_ready: [MonoMs; FLAVOR_COUNT],
    flavor_global_ready: MonoMs,
    peer_ready: MonoMs,
}

impl Default for CooldownBook {
    fn default() -> Self {
        Self {
            action_ready: [MonoMs(0); BEHAVIOR_COUNT],
            action_completed: [None; BEHAVIOR_COUNT],
            micro_ready: [MonoMs(0); MICRO_COUNT],
            micro_group_ready: [MonoMs(0); MICRO_GROUP_COUNT],
            flavor_ready: [MonoMs(0); FLAVOR_COUNT],
            flavor_global_ready: MonoMs(0),
            peer_ready: MonoMs(0),
        }
    }
}

impl CooldownBook {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_action_ready(&self, behavior: Behavior, now: MonoMs) -> bool {
        now >= self.action_ready[behavior.index()]
    }

    pub fn remaining_action_ms(&self, behavior: Behavior, now: MonoMs) -> u64 {
        self.action_ready[behavior.index()].0.saturating_sub(now.0)
    }

    /// 清空动作、微动作与同伴互动冷却（保留完成时间戳，供近期理毛等加权使用）。
    pub fn clear_all(&mut self) {
        self.action_ready = [MonoMs(0); BEHAVIOR_COUNT];
        self.micro_ready = [MonoMs(0); MICRO_COUNT];
        self.micro_group_ready = [MonoMs(0); MICRO_GROUP_COUNT];
        self.peer_ready = MonoMs(0);
    }

    pub fn set_action_cooldown(&mut self, behavior: Behavior, now: MonoMs, ms: u64) {
        self.action_ready[behavior.index()] = MonoMs(now.0.saturating_add(ms));
    }

    pub fn mark_action_completed(&mut self, behavior: Behavior, now: MonoMs) {
        self.action_completed[behavior.index()] = Some(now);
    }

    pub fn last_completed_at(&self, behavior: Behavior) -> Option<MonoMs> {
        self.action_completed[behavior.index()]
    }

    pub fn is_peer_ready(&self, now: MonoMs) -> bool {
        now >= self.peer_ready
    }

    pub fn is_micro_ready(&self, id: MicroId, now: MonoMs) -> bool {
        now >= self.micro_ready[id.index()]
    }

    pub fn set_micro_cooldown(&mut self, id: MicroId, now: MonoMs, ms: u64) {
        self.micro_ready[id.index()] = MonoMs(now.0.saturating_add(ms));
    }

    pub fn is_micro_group_ready(&self, group: MicroGroup, now: MonoMs) -> bool {
        now >= self.micro_group_ready[group.index()]
    }

    pub fn set_micro_group_cooldown(&mut self, group: MicroGroup, now: MonoMs, ms: u64) {
        self.micro_group_ready[group.index()] = MonoMs(now.0.saturating_add(ms));
    }

    pub fn is_flavor_ready(&self, reason: FlavorReason, now: MonoMs) -> bool {
        now >= self.flavor_global_ready && now >= self.flavor_ready[reason.index()]
    }

    pub fn mark_flavor_spoken(&mut self, reason: FlavorReason, now: MonoMs, cooldown_ms: u64) {
        self.flavor_ready[reason.index()] = MonoMs(now.0.saturating_add(cooldown_ms));
        self.flavor_global_ready = MonoMs(now.0.saturating_add(FLAVOR_GLOBAL_COOLDOWN_MS));
    }

    pub fn set_peer_cooldown(&mut self, now: MonoMs, ms: u64) {
        self.peer_ready = MonoMs(now.0.saturating_add(ms));
    }
}

/// 单拍推进当前动作的返回结果。
#[derive(Debug, Clone)]
pub enum StepOutcome {
    Continue,
    Done,
    Failed,
    /// 动作内部直接转入的明确后继（如 `ChaseCursor -> Pounce`、`Greet -> Nuzzle/ChasePeer`）。
    Transition(PlanStep),
}

/// 持有当前动作、计划队列、待办请求、冷却账本与单调步进水位。
#[derive(Debug, Clone)]
pub struct ActionRunner {
    pub active: ActiveAction,
    pub plan: ActionPlan,
    pub pending: Option<ActionRequest>,
    pub cooldowns: CooldownBook,
    pub last_step_at: Option<MonoMs>,
    pub last_non_idle: Option<(Behavior, MonoMs)>,
    pub(super) local_hour: Option<u8>,
}

impl Default for ActionRunner {
    fn default() -> Self {
        Self::new()
    }
}

impl ActionRunner {
    pub fn new() -> Self {
        Self {
            active: ActiveAction::idle_unstarted(),
            plan: ActionPlan::new(),
            pending: None,
            cooldowns: CooldownBook::new(),
            last_step_at: None,
            last_non_idle: None,
            local_hour: None,
        }
    }

    /// 清除计划与待办请求。
    pub fn clear_queue(&mut self) {
        self.plan.clear();
        self.pending = None;
    }

    /// 推进单调步进水位；同 `mono` 或时钟倒退返回 `None`（不回写）。
    pub fn advance_clock(&mut self, mono: MonoMs) -> Option<u64> {
        match self.last_step_at {
            None => {
                self.last_step_at = Some(mono);
                Some(0)
            }
            Some(prev) if mono <= prev => None,
            Some(prev) => {
                self.last_step_at = Some(mono);
                Some(mono.0 - prev.0)
            }
        }
    }

    /// 将单调步进水位清空为 `None`（用于开箱起止重置）。
    pub fn reset_clock(&mut self) {
        self.last_step_at = None;
    }
}
