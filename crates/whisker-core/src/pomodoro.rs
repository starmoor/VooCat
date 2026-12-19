//! 番茄钟陪伴模式纯内核状态机：单调时钟驱动、零外部依赖、零 OS 调用。
//! 负责 25/5、50/10 与自定义专注/休息循环、暂停恢复、跳过停止、低打扰静默判定与只读状态快照。
//! 子模块导航：预设配置、阶段与事件快照类型见 `pomodoro/types.rs`。

use crate::time::MonoMs;

mod types;
#[cfg(test)]
use types::MS_PER_MINUTE;
use types::format_mm_ss;
pub use types::{
    MAX_MINUTES, MIN_MINUTES, PomodoroCommand, PomodoroConfig, PomodoroEvent, PomodoroPhase,
    PomodoroPreset, PomodoroStatus,
};

/// 确定性单调时钟驱动的番茄钟状态机。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pomodoro {
    phase: PomodoroPhase,
    paused: bool,
    config: PomodoroConfig,
    cycle: u32,
    completed_cycles: u32,
    anchor: MonoMs,
    remaining_at_anchor_ms: u64,
}

impl Default for Pomodoro {
    fn default() -> Self {
        Self::new()
    }
}

impl Pomodoro {
    pub const fn new() -> Self {
        Self {
            phase: PomodoroPhase::Idle,
            paused: false,
            config: PomodoroConfig::from_preset(PomodoroPreset::Classic),
            cycle: 0,
            completed_cycles: 0,
            anchor: MonoMs(0),
            remaining_at_anchor_ms: 0,
        }
    }

    /// 启动（或以新配置重新启动）一轮番茄钟，立即进入第 1 轮专注阶段。
    pub fn start(&mut self, config: impl Into<PomodoroConfig>, now: MonoMs) -> PomodoroEvent {
        let raw = config.into();
        let safe = PomodoroConfig::new(raw.focus_mins, raw.break_mins);
        self.config = safe;
        self.phase = PomodoroPhase::Focus;
        self.paused = false;
        self.cycle = 1;
        self.completed_cycles = 0;
        self.anchor = now;
        self.remaining_at_anchor_ms = safe.focus_ms();
        PomodoroEvent::FocusStarted { cycle: self.cycle }
    }

    /// 暂停当前进行中的阶段并冻结剩余时长；空闲或已暂停时返回 `false`。
    pub fn pause(&mut self, now: MonoMs) -> bool {
        if self.phase == PomodoroPhase::Idle || self.paused {
            return false;
        }
        self.remaining_at_anchor_ms = self.remaining_ms(now);
        self.anchor = now;
        self.paused = true;
        true
    }

    /// 从暂停恢复计时，保留冻结的剩余时长；空闲或未暂停时返回 `false`。
    pub fn resume(&mut self, now: MonoMs) -> bool {
        if self.phase == PomodoroPhase::Idle || !self.paused {
            return false;
        }
        self.anchor = now;
        self.paused = false;
        true
    }

    /// 提前跳过当前阶段切入下一阶段（跳过专注不计入 `completed_cycles`）；空闲时返回 `None`。
    pub fn skip(&mut self, now: MonoMs) -> Option<PomodoroEvent> {
        match self.phase {
            PomodoroPhase::Idle => None,
            PomodoroPhase::Focus => {
                self.enter_break(now, false);
                Some(PomodoroEvent::BreakStarted { cycle: self.cycle })
            }
            PomodoroPhase::Break => {
                self.enter_next_focus(now);
                Some(PomodoroEvent::FocusStarted { cycle: self.cycle })
            }
        }
    }

    /// 停止番茄钟并清空运行状态；本就空闲时返回 `None`。
    pub fn stop(&mut self) -> Option<PomodoroEvent> {
        if self.phase == PomodoroPhase::Idle {
            return None;
        }
        self.phase = PomodoroPhase::Idle;
        self.paused = false;
        self.cycle = 0;
        self.completed_cycles = 0;
        self.anchor = MonoMs(0);
        self.remaining_at_anchor_ms = 0;
        Some(PomodoroEvent::Stopped)
    }

    /// 单调时钟推进：抗时间倒退、大步长跳过时单次最多触发当前阶段到期并切入下一阶段，绝不死循环。
    pub fn tick(&mut self, now: MonoMs) -> Option<PomodoroEvent> {
        if self.phase == PomodoroPhase::Idle || self.paused {
            return None;
        }
        let elapsed = now.0.saturating_sub(self.anchor.0);
        if elapsed < self.remaining_at_anchor_ms {
            return None;
        }
        match self.phase {
            PomodoroPhase::Idle => None,
            PomodoroPhase::Focus => {
                self.enter_break(now, true);
                Some(PomodoroEvent::BreakStarted { cycle: self.cycle })
            }
            PomodoroPhase::Break => {
                self.enter_next_focus(now);
                Some(PomodoroEvent::FocusStarted { cycle: self.cycle })
            }
        }
    }

    pub const fn phase(&self) -> PomodoroPhase {
        self.phase
    }

    pub const fn is_paused(&self) -> bool {
        self.paused
    }

    pub const fn config(&self) -> PomodoroConfig {
        self.config
    }

    pub const fn cycle(&self) -> u32 {
        self.cycle
    }

    pub const fn completed_cycles(&self) -> u32 {
        self.completed_cycles
    }

    /// 专注且未暂停时为 `true`，供上层低打扰安静态与声音/台词门控复用。
    pub const fn is_quiet_focus(&self) -> bool {
        matches!(self.phase, PomodoroPhase::Focus) && !self.paused
    }

    /// 当前阶段剩余毫秒数（空闲为 0；时间倒退时不会增长超过冻结值）。
    pub fn remaining_ms(&self, now: MonoMs) -> u64 {
        if self.phase == PomodoroPhase::Idle {
            return 0;
        }
        if self.paused {
            return self.remaining_at_anchor_ms;
        }
        let elapsed = now.0.saturating_sub(self.anchor.0);
        self.remaining_at_anchor_ms.saturating_sub(elapsed)
    }

    /// 以 `MM:SS` 格式输出当前阶段剩余时间（不足 1 秒但 > 0 毫秒向上取整为 `00:01`）。
    pub fn remaining_label(&self, now: MonoMs) -> String {
        format_mm_ss(self.remaining_ms(now))
    }

    /// 生成只读状态快照。
    pub fn status(&self, now: MonoMs) -> PomodoroStatus {
        let remaining_ms = self.remaining_ms(now);
        PomodoroStatus {
            phase: self.phase,
            paused: self.paused,
            config: self.config,
            cycle: self.cycle,
            completed_cycles: self.completed_cycles,
            remaining_ms,
            remaining_label: format_mm_ss(remaining_ms),
            quiet_focus: self.is_quiet_focus(),
        }
    }

    fn enter_break(&mut self, now: MonoMs, completed_focus: bool) {
        if completed_focus {
            self.completed_cycles = self.completed_cycles.saturating_add(1);
        }
        self.phase = PomodoroPhase::Break;
        self.paused = false;
        self.anchor = now;
        self.remaining_at_anchor_ms = self.config.break_ms();
    }

    fn enter_next_focus(&mut self, now: MonoMs) {
        self.cycle = self.cycle.saturating_add(1);
        self.phase = PomodoroPhase::Focus;
        self.paused = false;
        self.anchor = now;
        self.remaining_at_anchor_ms = self.config.focus_ms();
    }
}

#[cfg(test)]
mod tests;
