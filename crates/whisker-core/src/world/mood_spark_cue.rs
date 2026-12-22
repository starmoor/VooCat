//! 四情绪伴随微光信号纯内核状态机（Batch 81 · ID-89）：提供零依赖的四情绪独立触发、自动衰减包络、防重复覆盖及严守静默/隐私/退出门控的只读快照。

use super::World;

/// 四情绪伴随微光单次完整播放时长（毫秒）。
pub const MOOD_SPARK_CUE_DURATION_MS: u64 = 1_400;
/// 伴随微光短淡入时长（毫秒）。
pub const MOOD_SPARK_FADE_IN_MS: u64 = 180;
/// 伴随微光淡出时长（毫秒）。
pub const MOOD_SPARK_FADE_OUT_MS: u64 = 420;

/// 与四情绪拟猫声谱对齐的纯内核微光种类（零外部依赖）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MoodSparkCueKind {
    /// 打招呼颤音伴随微光。
    Greeting,
    /// 撒娇咕噜伴随微光。
    Affection,
    /// 委屈短哼伴随微光。
    Whimper,
    /// 逗猫咔哒双连音伴随微光。
    Playful,
}

impl MoodSparkCueKind {
    /// 全部四类情绪微光种类。
    pub const ALL: [Self; 4] = [
        Self::Greeting,
        Self::Affection,
        Self::Whimper,
        Self::Playful,
    ];
}

/// 供渲染叠层直接消费的只读伴随微光快照（零外部依赖）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MoodSparkCueSnapshot {
    /// 当前情绪微光种类。
    pub kind: MoodSparkCueKind,
    /// 归一化播放相位（`0.0..=1.0`，严格有限）。
    pub phase: f32,
    /// 可见度强度包络（`0.0..=1.0`，严格有限，含短淡入、稳态与淡出）。
    pub intensity: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ActiveMoodSpark {
    kind: MoodSparkCueKind,
    elapsed_ms: u64,
}

/// 四情绪伴随微光纯内核状态机（仅驻留内存，不写入 `Snapshot`）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MoodSparkCueState {
    active: Option<ActiveMoodSpark>,
}

impl MoodSparkCueState {
    /// 创建处于空闲态的新状态机。
    pub const fn new() -> Self {
        Self { active: None }
    }

    /// 触发指定情绪微光；激活中重复触发会被忽略，保留原 `kind` 与进度。
    pub fn trigger(&mut self, kind: MoodSparkCueKind) -> bool {
        if self.active.is_some() {
            return false;
        }
        self.active = Some(ActiveMoodSpark {
            kind,
            elapsed_ms: 0,
        });
        true
    }

    /// 立即取消并清空当前微光播放态。
    pub fn cancel(&mut self) {
        self.active = None;
    }

    /// 按单调步长 `dt_ms` 推进播放进度；满 `MOOD_SPARK_CUE_DURATION_MS` 自动归零回落空闲态。
    pub fn tick(&mut self, dt_ms: u64) {
        let Some(mut cur) = self.active else {
            return;
        };
        let next = cur.elapsed_ms.saturating_add(dt_ms);
        if next >= MOOD_SPARK_CUE_DURATION_MS {
            self.active = None;
        } else {
            cur.elapsed_ms = next;
            self.active = Some(cur);
        }
    }

    /// 结合外部静默门控推进状态机：命中门控时立即清空，恢复后不复活旧微光。
    pub fn tick_gated(&mut self, dt_ms: u64, blocked: bool) {
        if blocked {
            self.cancel();
            return;
        }
        self.tick(dt_ms);
    }

    /// 导出只读播放快照；空闲或已完成时返回 `None`。
    pub fn snapshot(&self) -> Option<MoodSparkCueSnapshot> {
        let cur = self.active?;
        let phase = (cur.elapsed_ms as f32 / MOOD_SPARK_CUE_DURATION_MS as f32).clamp(0.0, 1.0);
        let intensity = if cur.elapsed_ms < MOOD_SPARK_FADE_IN_MS {
            (cur.elapsed_ms as f32 / MOOD_SPARK_FADE_IN_MS as f32).clamp(0.0, 1.0)
        } else if cur.elapsed_ms > MOOD_SPARK_CUE_DURATION_MS - MOOD_SPARK_FADE_OUT_MS {
            let rem = MOOD_SPARK_CUE_DURATION_MS.saturating_sub(cur.elapsed_ms);
            (rem as f32 / MOOD_SPARK_FADE_OUT_MS as f32).clamp(0.0, 1.0)
        } else {
            1.0
        };
        Some(MoodSparkCueSnapshot {
            kind: cur.kind,
            phase,
            intensity,
        })
    }
}

impl World {
    /// 判断当前是否命中禁止伴随微光信号的静默、隐私、拖拽或离场门控。
    pub fn mood_spark_cue_blocked(&self) -> bool {
        self.do_not_disturb
            || self.perception.password_focus
            || self.cover.is_active()
            || self.onboard.is_some()
            || self.depart.is_some()
            || self.behavior.is_held()
            || self.behavior.is_physical()
    }

    /// 在通过 `World` 门控的前提下触发指定情绪微光。
    pub fn trigger_mood_spark_cue(
        &self,
        state: &mut MoodSparkCueState,
        kind: MoodSparkCueKind,
    ) -> bool {
        if self.mood_spark_cue_blocked() {
            state.cancel();
            return false;
        }
        state.trigger(kind)
    }

    /// 按 `World` 当前门控推进伴随微光；门控命中时即时清空防复活。
    pub fn tick_mood_spark_cue(&self, state: &mut MoodSparkCueState, dt_ms: u64) {
        state.tick_gated(dt_ms, self.mood_spark_cue_blocked());
    }

    /// 导出受 `World` 门控保护的只读伴随微光快照；门控命中时即时返回 `None`。
    pub fn mood_spark_cue_snapshot(
        &self,
        state: &MoodSparkCueState,
    ) -> Option<MoodSparkCueSnapshot> {
        if self.mood_spark_cue_blocked() {
            return None;
        }
        state.snapshot()
    }
}
