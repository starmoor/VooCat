//! 久坐喝水/伸懒腰休息提醒微特效信号纯内核状态机（Batch 85 · ID-87）：提供零依赖的 `WaterCup` / `StretchArc` 独立触发、自动衰减包络、防重复覆盖及严守静默/隐私/退出门控的只读快照。

use super::World;

/// 久坐休息提醒微特效单次完整播放时长（毫秒）。
pub const REST_CUE_DURATION_MS: u64 = 2_600;
/// 休息提醒微特效短淡入时长（毫秒）。
pub const REST_CUE_FADE_IN_MS: u64 = 260;
/// 休息提醒微特效淡出时长（毫秒）。
pub const REST_CUE_FADE_OUT_MS: u64 = 520;

/// 久坐休息提醒微特效种类（零外部依赖）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RestCueKind {
    /// 温水杯热气喝水提醒微特效。
    WaterCup,
    /// 伸懒腰舒展弧线提醒微特效。
    StretchArc,
}

impl RestCueKind {
    /// 全部两类休息提醒微特效种类。
    pub const ALL: [Self; 2] = [Self::WaterCup, Self::StretchArc];
}

/// 供渲染叠层直接消费的只读休息提醒快照（零外部依赖）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RestCueSnapshot {
    /// 当前休息提醒微特效种类。
    pub kind: RestCueKind,
    /// 归一化播放相位（`0.0..=1.0`，严格有限）。
    pub phase: f32,
    /// 可见度强度包络（`0.0..=1.0`，严格有限，含短淡入、稳态与淡出）。
    pub intensity: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ActiveRestCue {
    kind: RestCueKind,
    elapsed_ms: u64,
}

/// 久坐休息提醒微特效纯内核状态机（仅驻留内存，不写入 `Snapshot`）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RestCueState {
    active: Option<ActiveRestCue>,
}

impl RestCueState {
    /// 创建处于空闲态的新状态机。
    pub const fn new() -> Self {
        Self { active: None }
    }

    /// 触发指定休息提醒微特效；激活中重复触发会被忽略，保留原 `kind` 与进度。
    pub fn trigger(&mut self, kind: RestCueKind) -> bool {
        if self.active.is_some() {
            return false;
        }
        self.active = Some(ActiveRestCue {
            kind,
            elapsed_ms: 0,
        });
        true
    }

    /// 立即取消并清空当前播放态。
    pub fn cancel(&mut self) {
        self.active = None;
    }

    /// 按单调步长 `dt_ms` 推进播放进度；满 `REST_CUE_DURATION_MS` 自动归零回落空闲态。
    pub fn tick(&mut self, dt_ms: u64) {
        let Some(mut cur) = self.active else {
            return;
        };
        let next = cur.elapsed_ms.saturating_add(dt_ms);
        if next >= REST_CUE_DURATION_MS {
            self.active = None;
        } else {
            cur.elapsed_ms = next;
            self.active = Some(cur);
        }
    }

    /// 结合外部静默门控推进状态机：命中门控时立即清空，恢复后不复活旧微特效。
    pub fn tick_gated(&mut self, dt_ms: u64, blocked: bool) {
        if blocked {
            self.cancel();
            return;
        }
        self.tick(dt_ms);
    }

    /// 导出只读播放快照；空闲或已完成时返回 `None`。
    pub fn snapshot(&self) -> Option<RestCueSnapshot> {
        let cur = self.active?;
        let phase = (cur.elapsed_ms as f32 / REST_CUE_DURATION_MS as f32).clamp(0.0, 1.0);
        let intensity = if cur.elapsed_ms < REST_CUE_FADE_IN_MS {
            (cur.elapsed_ms as f32 / REST_CUE_FADE_IN_MS as f32).clamp(0.0, 1.0)
        } else if cur.elapsed_ms > REST_CUE_DURATION_MS - REST_CUE_FADE_OUT_MS {
            let rem = REST_CUE_DURATION_MS.saturating_sub(cur.elapsed_ms);
            (rem as f32 / REST_CUE_FADE_OUT_MS as f32).clamp(0.0, 1.0)
        } else {
            1.0
        };
        Some(RestCueSnapshot {
            kind: cur.kind,
            phase,
            intensity,
        })
    }
}

impl World {
    /// 判断当前是否命中禁止休息提醒微特效信号的静默、隐私、拖拽或离场门控。
    pub fn rest_cue_blocked(&self) -> bool {
        self.do_not_disturb
            || self.perception.password_focus
            || self.cover.is_active()
            || self.onboard.is_some()
            || self.depart.is_some()
            || self.behavior.is_held()
            || self.behavior.is_physical()
    }

    /// 在通过 `World` 门控的前提下触发指定休息提醒微特效。
    pub fn trigger_rest_cue(&self, state: &mut RestCueState, kind: RestCueKind) -> bool {
        if self.rest_cue_blocked() {
            state.cancel();
            return false;
        }
        state.trigger(kind)
    }

    /// 按 `World` 当前门控推进休息提醒微特效；门控命中时即时清空防复活。
    pub fn tick_rest_cue(&self, state: &mut RestCueState, dt_ms: u64) {
        state.tick_gated(dt_ms, self.rest_cue_blocked());
    }

    /// 导出受 `World` 门控保护的只读休息提醒快照；门控命中时即时返回 `None`。
    pub fn rest_cue_snapshot(&self, state: &RestCueState) -> Option<RestCueSnapshot> {
        if self.rest_cue_blocked() {
            return None;
        }
        state.snapshot()
    }
}
