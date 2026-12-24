//! 原生实时数值调试窗口的数据快照与双向编辑/触发契约（临时覆写仅驻留内存，窗顶地形与眼神模式开关写入设置）。

use whisker_core::{
    behavior::WindowPassMode,
    geom::Point,
    stats::{Needs, Personality},
    world::DebugOverrides,
};

/// 可由复选框切换“计算值/临时调试覆写”的字段快照。
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct OverrideField<T> {
    /// 当前实际生效的值（未覆写时等于 `computed`）。
    pub value: T,
    /// 未覆写时由公式或开发期固定接口给出的基准值。
    pub computed: T,
    /// 是否正处于临时调试覆写状态。
    pub overridden: bool,
}

/// 单个自主日常候选动作的权重、门控与归一化概率快照。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AmbientSlotSnapshot {
    pub label: String,
    pub weight: OverrideField<f32>,
    pub eligible: bool,
    pub pct: Option<f32>,
    /// 被门控拦住时的简短中文原因；通过时为空字符串。
    pub reason: String,
}

/// 调试面板动作直触列表（含地形位移、日常行为、道具演出与隐藏实验）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DebugTrigger {
    WalkLeft,
    WalkRight,
    JumpWindow,
    JumpUp,
    JumpDown,
    JumpHighest,
    JumpFloor,
    ShowStatus,
    Peek,
    Groom,
    Yawn,
    Stretch,
    Type,
    Knead,
    Pounce,
    Watch,
    Sleep,
    Idle,
    ClearCooldowns,
    RefreshTerrain,
    TogglePeekBox,
    ToggleYarnBall,
    ToggleSunbath,
    ToggleScratch,
    TriggerPawprints,
    ToggleNest,
    ToggleDeskPlant,
    WaterDeskPlant,
    ResetProps,
    DrinkTogether,
    CycleDailyMood,
    ToggleBreathingGuide,
    ExportSticker,
    ToggleLaser,
    ReplayOnboard,
    DailyReview,
    WeeklyRecap,
}

/// 调试面板提交的一次全量编辑载荷。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DebugEdit {
    pub needs: Needs,
    pub personality: Personality,
    pub age_months: f32,
    pub pos: Option<Point>,
    pub overrides: DebugOverrides,
}

/// 调试窗口触发的常用 CLI 快捷命令（由运行时按内存态直调或后台异步执行）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DebugCliCommand {
    Doctor,
    UsageSummary,
    UsageTokens,
    DumpTerrain,
    DumpTerrainSvg,
    SimSay { text: String, kind: String },
    SimOnboardReplay,
    SimMicro { id: String },
    ModReload,
    InstanceStart { id: String },
    InstanceStop { id: String },
    LlmPing,
    Replay { path: String },
}

/// 平台调试窗口回传给运行时的用户操作。
#[derive(Debug, Clone, PartialEq)]
pub enum DebugAction {
    Apply(DebugEdit),
    ClearOverrides,
    Trigger(DebugTrigger),
    SetWindowTerrain(bool),
    SetGazeAction(bool),
    ClearLog,
    PomodoroStart25,
    PomodoroTogglePause,
    PomodoroSkip,
    PomodoroStop,
    RunCli(DebugCliCommand),
    Bio(crate::bio_debug::BioDebugAction),
}

/// 调试窗口展示用的完整只读快照。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DebugSnapshot {
    pub id: String,
    pub behavior: String,
    pub mode: String,
    pub fps: f32,
    pub pos: (i32, i32),
    pub scale: f32,
    pub hunger: f32,
    pub thirst: f32,
    pub fatigue: f32,
    pub fatness: f32,
    pub health: f32,
    pub muscle: f32,
    pub happiness: f32,
    pub mood: OverrideField<f32>,
    pub body_weight_kg: OverrideField<f32>,
    pub personality_label: String,
    pub temperament: f32,
    pub affectionate: f32,
    pub curious: f32,
    pub effective_lively: f32,
    pub effective_lazy: f32,
    pub age_months: f32,
    pub breed_label: String,
    pub affect: [f32; 3],
    pub affect_label: String,
    pub use_fixed_jump_envelope: bool,
    pub max_jump_hops: usize,
    pub up_max_y: OverrideField<f32>,
    pub up_max_dx: OverrideField<f32>,
    pub hop_min_dx: OverrideField<f32>,
    pub hop_max_dx: OverrideField<f32>,
    pub down_max_y: OverrideField<f32>,
    pub down_max_dx: OverrideField<f32>,
    pub use_fixed_action_weights: bool,
    pub window_pass_mode: WindowPassMode,
    pub allow_pass_without_exit: bool,
    pub ambient: [AmbientSlotSnapshot; 5],
    pub support_label: String,
    pub support_y: i32,
    pub foot: (i32, i32),
    pub window_platforms: usize,
    pub min_jump_y: i32,
    pub highest_reachable_y: Option<i32>,
    pub nearest_unreachable: Option<(u64, i32, i32)>,
    pub window_terrain: bool,
    pub gaze_action: bool,
    pub do_not_disturb: bool,
    pub gaze_mode: String,
    pub presence: String,
    pub work_minutes: u64,
    pub focus_app: Option<String>,
    pub cover_phase: String,
    pub peers: usize,
    pub working_set_mb: Option<f32>,
    pub private_mb: Option<f32>,
    pub pomodoro_summary: String,
    pub memory_summary: String,
    /// 实时互动画像遥测（来自 `World::engagement_snapshot()`）。
    pub engagement_willingness: f32,
    pub playfulness: f32,
    pub mood_score: f32,
    pub lively_norm: f32,
    pub curious_norm: f32,
    pub affectionate_norm: f32,
    pub hand_play_reaction: String,
    pub hand_play_active: bool,
    pub stationary_lock: bool,
    /// 实时天气同步状态简讯。
    pub weather_sync_summary: String,
    pub log: (u64, String),
    pub feedback: Option<(u64, String)>,
    pub bio: crate::bio_debug::BioDebugSnapshot,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_snapshot_default_and_pomodoro_actions_are_compatible() {
        let snap = DebugSnapshot::default();
        assert!(snap.pomodoro_summary.is_empty());
        assert!(snap.memory_summary.is_empty());
        assert!(snap.bio.override_banner.is_none());
        let actions = [
            DebugAction::PomodoroStart25,
            DebugAction::PomodoroTogglePause,
            DebugAction::PomodoroSkip,
            DebugAction::PomodoroStop,
            DebugAction::RunCli(DebugCliCommand::Doctor),
            DebugAction::RunCli(DebugCliCommand::UsageSummary),
            DebugAction::RunCli(DebugCliCommand::UsageTokens),
            DebugAction::RunCli(DebugCliCommand::DumpTerrain),
            DebugAction::RunCli(DebugCliCommand::DumpTerrainSvg),
            DebugAction::RunCli(DebugCliCommand::SimSay {
                text: "喵".into(),
                kind: "passive".into(),
            }),
            DebugAction::RunCli(DebugCliCommand::SimOnboardReplay),
            DebugAction::RunCli(DebugCliCommand::SimMicro {
                id: "ear_twitch".into(),
            }),
            DebugAction::RunCli(DebugCliCommand::ModReload),
            DebugAction::RunCli(DebugCliCommand::InstanceStart { id: String::new() }),
            DebugAction::RunCli(DebugCliCommand::InstanceStop { id: "cat-1".into() }),
            DebugAction::RunCli(DebugCliCommand::LlmPing),
            DebugAction::RunCli(DebugCliCommand::Replay {
                path: "sample.ndjson".into(),
            }),
            DebugAction::Bio(crate::bio_debug::BioDebugAction::ResetTuning),
        ];
        assert_eq!(actions.len(), 18);
    }
}
