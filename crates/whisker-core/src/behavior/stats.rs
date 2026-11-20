//! 仅测试编译的行为状态机与微动作确定性统计钩子（零运行期开销）。

use std::collections::HashMap;

use crate::mind::FlavorReason;

use super::{
    Behavior,
    micro::{MICRO_COUNT, MicroId},
};

const BEHAVIOR_COUNT: usize = 18;

const fn behavior_index(b: Behavior) -> usize {
    match b {
        Behavior::Sleep => 0,
        Behavior::Idle => 1,
        Behavior::Walk => 2,
        Behavior::Watch => 3,
        Behavior::ChaseCursor => 4,
        Behavior::ChasePeer => 5,
        Behavior::Pounce => 6,
        Behavior::Type => 7,
        Behavior::Stretch => 8,
        Behavior::Greet => 9,
        Behavior::Nuzzle => 10,
        Behavior::Held => 11,
        Behavior::Drop => 12,
        Behavior::Groom => 13,
        Behavior::Yawn => 14,
        Behavior::Jump => 15,
        Behavior::Peek => 16,
        Behavior::Knead => 17,
    }
}

/// 仅 `#[cfg(test)]` 下收集的行为进入、状态切换、微动作触发与风味台词命中统计快照。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BehaviorStats {
    behavior_entries: [u64; BEHAVIOR_COUNT],
    transitions: u64,
    micro_triggers: [u64; MICRO_COUNT],
    flavor_hits: HashMap<FlavorReason, u64>,
}

impl BehaviorStats {
    pub(super) fn record_behavior(&mut self, prev: Behavior, next: Behavior) {
        let idx = behavior_index(next);
        self.behavior_entries[idx] = self.behavior_entries[idx].saturating_add(1);
        if prev != next {
            self.transitions = self.transitions.saturating_add(1);
        }
    }

    pub(super) fn record_micro(&mut self, id: MicroId) {
        let idx = id.index();
        self.micro_triggers[idx] = self.micro_triggers[idx].saturating_add(1);
    }

    pub(super) fn record_flavor(&mut self, reason: FlavorReason) {
        let entry = self.flavor_hits.entry(reason).or_insert(0);
        *entry = entry.saturating_add(1);
    }

    pub(super) fn reset(&mut self) {
        self.behavior_entries = [0; BEHAVIOR_COUNT];
        self.transitions = 0;
        self.micro_triggers = [0; MICRO_COUNT];
        self.flavor_hits.clear();
    }

    /// 指定主行为被进入的总次数。
    pub fn behavior_count(&self, behavior: Behavior) -> u64 {
        self.behavior_entries[behavior_index(behavior)]
    }

    /// 所有主行为进入总次数。
    pub fn total_behavior_entries(&self) -> u64 {
        self.behavior_entries.iter().copied().sum()
    }

    /// 实际发生状态改变（`prev != next`）的切换总次数。
    pub fn transition_count(&self) -> u64 {
        self.transitions
    }

    /// 指定微动作被触发的总次数。
    pub fn micro_count(&self, id: MicroId) -> u64 {
        self.micro_triggers[id.index()]
    }

    /// 所有微动作触发总次数。
    pub fn total_micro_triggers(&self) -> u64 {
        self.micro_triggers.iter().copied().sum()
    }

    /// 指定风味台词原因命中闸门的总次数。
    pub fn flavor_count(&self, reason: FlavorReason) -> u64 {
        self.flavor_hits.get(&reason).copied().unwrap_or(0)
    }

    /// 所有风味台词命中闸门的总次数。
    pub fn total_flavor_hits(&self) -> u64 {
        self.flavor_hits.values().copied().sum()
    }
}

impl super::BehaviorState {
    /// 返回当前测试期行为、状态切换、微动作与 `Flavor` 统计快照。
    #[cfg(test)]
    pub fn stats_snapshot(&self) -> BehaviorStats {
        self.stats.clone()
    }

    /// 清零测试期行为、状态切换、微动作与 `Flavor` 统计计数。
    #[cfg(test)]
    pub fn reset_stats(&mut self) {
        self.stats.reset();
    }
}
