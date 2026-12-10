//! 番茄钟陪伴模式纯内核状态机：单调时钟驱动、零外部依赖、零 OS 调用。
//! 负责 25/5、50/10 与自定义专注/休息循环、暂停恢复、跳过停止、低打扰静默判定与只读状态快照。

use crate::time::MonoMs;

/// 专注与休息时长的最小/最大分钟数，防止 0 分钟死循环或异常大值溢出。
pub const MIN_MINUTES: u16 = 1;
pub const MAX_MINUTES: u16 = 180;

const MS_PER_MINUTE: u64 = 60_000;

/// 番茄钟预设方案。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PomodoroPreset {
    /// 经典 25 分钟专注 / 5 分钟休息。
    #[default]
    Classic,
    /// 深度 50 分钟专注 / 10 分钟休息。
    Deep,
    /// 自定义分钟数（构造配置时自动钳制到 `1..=180`）。
    Custom { focus_mins: u16, break_mins: u16 },
}

impl PomodoroPreset {
    pub const fn to_config(self) -> PomodoroConfig {
        PomodoroConfig::from_preset(self)
    }
}

/// 经过安全钳制的番茄钟时长配置。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PomodoroConfig {
    pub focus_mins: u16,
    pub break_mins: u16,
}

impl Default for PomodoroConfig {
    fn default() -> Self {
        Self::from_preset(PomodoroPreset::Classic)
    }
}

impl From<PomodoroPreset> for PomodoroConfig {
    fn from(preset: PomodoroPreset) -> Self {
        Self::from_preset(preset)
    }
}

impl PomodoroConfig {
    /// 按给定分钟数构造配置，自动钳制到 `1..=180` 分钟。
    pub const fn new(focus_mins: u16, break_mins: u16) -> Self {
        Self {
            focus_mins: clamp_mins(focus_mins),
            break_mins: clamp_mins(break_mins),
        }
    }

    pub const fn from_preset(preset: PomodoroPreset) -> Self {
        match preset {
            PomodoroPreset::Classic => Self::new(25, 5),
            PomodoroPreset::Deep => Self::new(50, 10),
            PomodoroPreset::Custom {
                focus_mins,
                break_mins,
            } => Self::new(focus_mins, break_mins),
        }
    }

    pub const fn focus_ms(self) -> u64 {
        (self.focus_mins as u64) * MS_PER_MINUTE
    }

    pub const fn break_ms(self) -> u64 {
        (self.break_mins as u64) * MS_PER_MINUTE
    }
}

const fn clamp_mins(mins: u16) -> u16 {
    if mins < MIN_MINUTES {
        MIN_MINUTES
    } else if mins > MAX_MINUTES {
        MAX_MINUTES
    } else {
        mins
    }
}

/// 番茄钟当前所处阶段。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PomodoroPhase {
    #[default]
    Idle,
    Focus,
    Break,
}

impl PomodoroPhase {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Focus => "focus",
            Self::Break => "break",
        }
    }
}

/// 驱动内核番茄钟状态机的控制命令。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PomodoroCommand {
    Start(PomodoroConfig),
    Pause,
    Resume,
    Skip,
    Stop,
}

/// 状态机对外发出的阶段迁移事件。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PomodoroEvent {
    FocusStarted {
        cycle: u32,
    },
    /// 休息点事件：供上层触发伸懒腰动画与常驻休息提醒。
    BreakStarted {
        cycle: u32,
    },
    Stopped,
}

/// 供 UI、托盘与状态查询使用的只读番茄钟快照。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PomodoroStatus {
    pub phase: PomodoroPhase,
    pub paused: bool,
    pub config: PomodoroConfig,
    pub cycle: u32,
    pub completed_cycles: u32,
    pub remaining_ms: u64,
    pub remaining_label: String,
    pub quiet_focus: bool,
}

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

fn format_mm_ss(remaining_ms: u64) -> String {
    let total_secs = remaining_ms.div_ceil(1000);
    let mins = total_secs / 60;
    let secs = total_secs % 60;
    format!("{mins:02}:{secs:02}")
}

#[cfg(test)]
mod tests;
