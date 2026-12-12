//! 活动动作实例、定长环形动作计划与单槽待办请求。

use crate::{geom::Point, time::MonoMs};

use super::super::{
    Behavior, IDLE_MIN_MS,
    spec::{Priority, SupportReq},
};
use super::{
    ActionPayload, JumpPhase, MAX_PLAN_STEPS, PENDING_REQUEST_TTL_MS, PouncePhase, StepFail,
    WalkPurpose,
};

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
                self.deadline = Some(MonoMs(now.0.saturating_add(IDLE_MIN_MS)));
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
