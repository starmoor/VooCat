//! 零堆分配定长冷却账本、单拍步进结果与动作运行器。

use crate::{
    mind::{FLAVOR_COUNT, FlavorReason},
    time::MonoMs,
};

use super::super::{
    Behavior,
    micro::{MICRO_COUNT, MICRO_GROUP_COUNT, MicroGroup, MicroId},
    spec::BEHAVIOR_COUNT,
};
use super::{ActionPlan, ActionRequest, ActiveAction, FLAVOR_GLOBAL_COOLDOWN_MS, PlanStep};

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
    pub(in super::super) local_hour: Option<u8>,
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
