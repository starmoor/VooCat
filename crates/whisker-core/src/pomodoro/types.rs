//! 番茄钟陪伴模式的预设方案、时长配置、阶段枚举、控制命令、迁移事件与只读快照类型。

/// 专注与休息时长的最小/最大分钟数，防止 0 分钟死循环或异常大值溢出。
pub const MIN_MINUTES: u16 = 1;
pub const MAX_MINUTES: u16 = 180;

pub(super) const MS_PER_MINUTE: u64 = 60_000;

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

pub(super) fn format_mm_ss(remaining_ms: u64) -> String {
    let total_secs = remaining_ms.div_ceil(1000);
    let mins = total_secs / 60;
    let secs = total_secs % 60;
    format!("{mins:02}:{secs:02}")
}
