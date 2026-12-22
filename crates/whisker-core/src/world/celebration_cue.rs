//! 纪念日与里程碑轻庆祝彩屑信号纯内核状态机（Batch 79 · ID-88）：提供零依赖的自动衰减包络、播放中防连发与严守静默/隐私/退出门控的只读快照。

use super::World;

/// 轻庆祝彩屑单次完整播放时长（毫秒）。
pub const CELEBRATION_CUE_DURATION_MS: u64 = 3_200;
/// 轻庆祝淡入时长（毫秒）。
pub const CELEBRATION_FADE_IN_MS: u64 = 320;
/// 轻庆祝淡出时长（毫秒）。
pub const CELEBRATION_FADE_OUT_MS: u64 = 640;

/// 供渲染原语 `CelebrationFxSpec` 对齐消费的只读轻庆祝快照（零外部依赖）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CelebrationCueSnapshot {
    /// 归一化播放相位（`0.0..=1.0`，严格有限）。
    pub phase: f32,
    /// 可见度强度包络（`0.0..=1.0`，严格有限，含短淡入、稳态与淡出）。
    pub intensity: f32,
    /// 确定性彩屑分布种子。
    pub seed: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ActiveCelebration {
    seed: u32,
    elapsed_ms: u64,
}

/// 轻庆祝彩屑纯内核状态机（仅驻留内存，不写入 `Snapshot`）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CelebrationCueState {
    active: Option<ActiveCelebration>,
}

impl CelebrationCueState {
    /// 创建处于空闲态的新状态机。
    pub const fn new() -> Self {
        Self { active: None }
    }

    /// 触发一次轻庆祝动画；播放中重复触发会被忽略，避免连发重置或溢出。
    pub fn trigger(&mut self, seed: u32) -> bool {
        if self.active.is_some() {
            return false;
        }
        self.active = Some(ActiveCelebration {
            seed,
            elapsed_ms: 0,
        });
        true
    }

    /// 立即取消并清空当前播放态。
    pub fn cancel(&mut self) {
        self.active = None;
    }

    /// 按单调步长 `dt_ms` 推进播放进度；满 `CELEBRATION_CUE_DURATION_MS` 自动归零回落空闲态。
    pub fn tick(&mut self, dt_ms: u64) {
        let Some(mut cur) = self.active else {
            return;
        };
        let next = cur.elapsed_ms.saturating_add(dt_ms);
        if next >= CELEBRATION_CUE_DURATION_MS {
            self.active = None;
        } else {
            cur.elapsed_ms = next;
            self.active = Some(cur);
        }
    }

    /// 结合外部静默门控推进状态机：命中门控时立即清空，恢复后不复活旧动画。
    pub fn tick_gated(&mut self, dt_ms: u64, blocked: bool) {
        if blocked {
            self.cancel();
            return;
        }
        self.tick(dt_ms);
    }

    /// 导出只读播放快照；空闲或已完成时返回 `None`。
    pub fn snapshot(&self) -> Option<CelebrationCueSnapshot> {
        let cur = self.active?;
        let phase = (cur.elapsed_ms as f32 / CELEBRATION_CUE_DURATION_MS as f32).clamp(0.0, 1.0);
        let intensity = if cur.elapsed_ms < CELEBRATION_FADE_IN_MS {
            (cur.elapsed_ms as f32 / CELEBRATION_FADE_IN_MS as f32).clamp(0.0, 1.0)
        } else if cur.elapsed_ms > CELEBRATION_CUE_DURATION_MS - CELEBRATION_FADE_OUT_MS {
            let rem = CELEBRATION_CUE_DURATION_MS.saturating_sub(cur.elapsed_ms);
            (rem as f32 / CELEBRATION_FADE_OUT_MS as f32).clamp(0.0, 1.0)
        } else {
            1.0
        };
        Some(CelebrationCueSnapshot {
            phase,
            intensity,
            seed: cur.seed,
        })
    }
}

impl World {
    /// 判断当前是否命中禁止轻庆祝信号的静默、隐私、拖拽或离场门控。
    pub fn celebration_cue_blocked(&self) -> bool {
        self.do_not_disturb
            || self.perception.password_focus
            || self.cover.is_active()
            || self.onboard.is_some()
            || self.depart.is_some()
            || self.behavior.is_held()
            || self.behavior.is_physical()
    }

    /// 在通过 `World` 门控的前提下触发轻庆祝动画。
    pub fn trigger_celebration_cue(&self, state: &mut CelebrationCueState, seed: u32) -> bool {
        if self.celebration_cue_blocked() {
            state.cancel();
            return false;
        }
        state.trigger(seed)
    }

    /// 按 `World` 当前门控推进轻庆祝动画；门控命中时即时清空防复活。
    pub fn tick_celebration_cue(&self, state: &mut CelebrationCueState, dt_ms: u64) {
        state.tick_gated(dt_ms, self.celebration_cue_blocked());
    }

    /// 导出受 `World` 门控保护的只读轻庆祝快照；门控命中时即时返回 `None`。
    pub fn celebration_cue_snapshot(
        &self,
        state: &CelebrationCueState,
    ) -> Option<CelebrationCueSnapshot> {
        if self.celebration_cue_blocked() {
            return None;
        }
        state.snapshot()
    }
}
