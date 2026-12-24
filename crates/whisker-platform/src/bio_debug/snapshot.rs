//! Phase 2 T6 调试面板四分区纯契约：状态直写载荷、时间快进枚举、只读因果遥测与面板动作指令。

use super::{
    audit::BioAuditEntry,
    estimator::{BioGuideEstimate, BioGuideInput, estimate_bio_guide},
    tuning::{BioTuning, GrowthPacePreset},
};

/// 能量结余池允许的闭区间（`[-300.0, +300.0] kcal`）。
pub const ENERGY_BALANCE_RANGE: (f32, f32) = (-300.0, 300.0);
/// 玩法习得亲和度允许的闭区间（`[0.60, 1.80]`）。
pub const PLAY_HABIT_RANGE: (f32, f32) = (0.60, 1.80);
/// 主人作息相位微偏允许的闭区间（`[-2.5, +2.5]` 小时）。
pub const OWNER_PEAK_OFFSET_RANGE: (f32, f32) = (-2.5, 2.5);

/// 分区 1：状态直写区载荷（用于即时验收体态、饱腹、犯腻、社交电量、信任与瞬时情绪）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BioStateWrite {
    /// 体脂 `0.0..=100.0`。
    pub body_fat: f32,
    /// 肌肉量 `0.0..=100.0`。
    pub muscle: f32,
    /// 机械胃充盈度 `0.0..=1.0`。
    pub stomach_fullness: f32,
    /// 零食犯腻度 `0.0..=1.0`。
    pub treat_satiation: f32,
    /// 能量结余池 `-300.0..=300.0 kcal`。
    pub energy_balance: f32,
    /// 社交电量 `0.0..=1.0`。
    pub social_battery: f32,
    /// 长期信任度 `0.0..=100.0`。
    pub trust: f32,
    /// 瞬时情绪三通道 `[joy, fear, anger]`，各自 `0.0..=1.0`。
    pub affect: [f32; 3],
}

impl Default for BioStateWrite {
    fn default() -> Self {
        Self {
            body_fat: 30.0,
            muscle: 35.0,
            stomach_fullness: 0.0,
            treat_satiation: 0.0,
            energy_balance: 0.0,
            social_battery: 1.0,
            trust: 35.0,
            affect: [0.0, 0.0, 0.0],
        }
    }
}

impl BioStateWrite {
    /// 返回全部字段经非有限回退与闭区间钳制后的安全直写载荷。
    pub fn sanitized(&self) -> Self {
        let base = Self::default();
        Self {
            body_fat: clamp_or_default(self.body_fat, 0.0, 100.0, base.body_fat),
            muscle: clamp_or_default(self.muscle, 0.0, 100.0, base.muscle),
            stomach_fullness: clamp_or_default(
                self.stomach_fullness,
                0.0,
                1.0,
                base.stomach_fullness,
            ),
            treat_satiation: clamp_or_default(self.treat_satiation, 0.0, 1.0, base.treat_satiation),
            energy_balance: clamp_or_default(
                self.energy_balance,
                ENERGY_BALANCE_RANGE.0,
                ENERGY_BALANCE_RANGE.1,
                base.energy_balance,
            ),
            social_battery: clamp_or_default(self.social_battery, 0.0, 1.0, base.social_battery),
            trust: clamp_or_default(self.trust, 0.0, 100.0, base.trust),
            affect: [
                clamp_or_default(self.affect[0], 0.0, 1.0, 0.0),
                clamp_or_default(self.affect[1], 0.0, 1.0, 0.0),
                clamp_or_default(self.affect[2], 0.0, 1.0, 0.0),
            ],
        }
    }
}

/// 分区 3：时间快进与场景模拟步长枚举。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BioTimeStep {
    /// 推进 1 小时（真实 `tick` / Tier 1 短离）。
    Plus1Hour,
    /// 推进 8 小时过夜（Tier 2 睡眠补算）。
    Overnight8Hours,
    /// 推进 24 小时（Tier 3 自主维持）。
    Plus24Hours,
    /// 推进 3 天离线（Tier 3/4 离线回归验收）。
    Offline3Days,
}

impl BioTimeStep {
    /// 全部快进按钮选项（按时长升序）。
    pub const ALL: [Self; 4] = [
        Self::Plus1Hour,
        Self::Overnight8Hours,
        Self::Plus24Hours,
        Self::Offline3Days,
    ];

    /// 返回快进小时数。
    pub const fn hours(self) -> f32 {
        match self {
            Self::Plus1Hour => 1.0,
            Self::Overnight8Hours => 8.0,
            Self::Plus24Hours => 24.0,
            Self::Offline3Days => 72.0,
        }
    }

    /// 返回快进秒数。
    pub const fn seconds(self) -> u64 {
        match self {
            Self::Plus1Hour => 3_600,
            Self::Overnight8Hours => 28_800,
            Self::Plus24Hours => 86_400,
            Self::Offline3Days => 259_200,
        }
    }

    /// 是否应走离线补算路径（`> 1h` 走 4 档离线追赶，`+1h` 走真实在线 `tick`）。
    pub const fn uses_offline_catchup(self) -> bool {
        !matches!(self, Self::Plus1Hour)
    }

    /// 返回稳定英文 `snake_case` 审计键名。
    pub const fn key(self) -> &'static str {
        match self {
            Self::Plus1Hour => "plus_1h",
            Self::Overnight8Hours => "overnight_8h",
            Self::Plus24Hours => "plus_24h",
            Self::Offline3Days => "offline_3d",
        }
    }

    /// 返回调试按钮展示标签。
    pub const fn label(self) -> &'static str {
        match self {
            Self::Plus1Hour => "+1h",
            Self::Overnight8Hours => "+8h 过夜",
            Self::Plus24Hours => "+24h",
            Self::Offline3Days => "+3d 离线",
        }
    }
}

/// 5 类玩法习得亲和度快照（对应 `emergence.rs` 五类玩法，值域 `[0.60, 1.80]`）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlayHabitsSnapshot {
    pub yarn_ball: f32,
    pub peek_box: f32,
    pub sunbath: f32,
    pub cozy_nest: f32,
    pub scratch_break: f32,
}

impl Default for PlayHabitsSnapshot {
    fn default() -> Self {
        Self {
            yarn_ball: 1.0,
            peek_box: 1.0,
            sunbath: 1.0,
            cozy_nest: 1.0,
            scratch_break: 1.0,
        }
    }
}

impl PlayHabitsSnapshot {
    /// 钳位全部亲和度到合法闭区间 `[0.60, 1.80]`。
    pub fn sanitized(&self) -> Self {
        Self {
            yarn_ball: clamp_or_default(
                self.yarn_ball,
                PLAY_HABIT_RANGE.0,
                PLAY_HABIT_RANGE.1,
                1.0,
            ),
            peek_box: clamp_or_default(self.peek_box, PLAY_HABIT_RANGE.0, PLAY_HABIT_RANGE.1, 1.0),
            sunbath: clamp_or_default(self.sunbath, PLAY_HABIT_RANGE.0, PLAY_HABIT_RANGE.1, 1.0),
            cozy_nest: clamp_or_default(
                self.cozy_nest,
                PLAY_HABIT_RANGE.0,
                PLAY_HABIT_RANGE.1,
                1.0,
            ),
            scratch_break: clamp_or_default(
                self.scratch_break,
                PLAY_HABIT_RANGE.0,
                PLAY_HABIT_RANGE.1,
                1.0,
            ),
        }
    }
}

/// 分区 4：只读因果遥测快照。
#[derive(Debug, Clone, PartialEq)]
pub struct BioTelemetrySnapshot {
    /// 每小时静息基础代谢（`kcal/h`）。
    pub bmr_per_hour: f32,
    /// 当前能量结余池（`kcal`）。
    pub energy_balance: f32,
    /// 当日已累计活跃运动消耗（`kcal`）。
    pub daily_active_kcal: f32,
    /// L4 派生性格软硬 `0.0..=100.0`。
    pub effective_softness: f32,
    /// L4 派生亲人/恋食依赖 `0.0..=100.0`。
    pub effective_dependency: f32,
    /// L4 派生活力 `0.0..=100.0`。
    pub effective_lively: f32,
    /// 5 类玩法习得亲和度。
    pub habits: PlayHabitsSnapshot,
    /// 主人作息相位微偏（`[-2.5, +2.5]` 小时）。
    pub owner_peak_hour_offset: f32,
    /// 社交电量是否处于过刺激迟滞态。
    pub overstimulated: bool,
    /// 是否已达成信任解锁露肚皮。
    pub belly_unlocked: bool,
    /// 最近最多 10 条 `target = "bio"` 审计日志。
    pub recent_bio_logs: Vec<BioAuditEntry>,
}

impl Default for BioTelemetrySnapshot {
    fn default() -> Self {
        Self {
            bmr_per_hour: 9.0,
            energy_balance: 0.0,
            daily_active_kcal: 0.0,
            effective_softness: 50.0,
            effective_dependency: 50.0,
            effective_lively: 50.0,
            habits: PlayHabitsSnapshot::default(),
            owner_peak_hour_offset: 0.0,
            overstimulated: false,
            belly_unlocked: false,
            recent_bio_logs: Vec::new(),
        }
    }
}

/// 调试面板 4 个功能区的完整只读视图快照（与具体 GUI 解耦）。
#[derive(Debug, Clone, PartialEq)]
pub struct BioDebugSnapshot {
    /// 分区 1：当前可直写的生理与情绪状态。
    pub state: BioStateWrite,
    /// 分区 2：仅驻留内存的 `BioTuning` 覆盖参数。
    pub tuning: BioTuning,
    /// 分区 2 顶部覆盖警示文案（未覆盖时为 `None`）。
    pub override_banner: Option<&'static str>,
    /// 分区 4：只读因果遥测。
    pub telemetry: BioTelemetrySnapshot,
    /// 分区 4：实时「计算型指南」天数估算结果。
    pub guide: BioGuideEstimate,
}

impl Default for BioDebugSnapshot {
    fn default() -> Self {
        Self::build(
            BioStateWrite::default(),
            BioTuning::default(),
            BioTelemetrySnapshot::default(),
        )
    }
}

impl BioDebugSnapshot {
    /// 由实时状态、内存覆盖参数与遥测自动拼装完整四分区快照，并同步生成「计算型指南」。
    pub fn build(
        state: BioStateWrite,
        tuning: BioTuning,
        mut telemetry: BioTelemetrySnapshot,
    ) -> Self {
        let clean_state = state.sanitized();
        let clean_tuning = tuning.sanitized();
        telemetry.habits = telemetry.habits.sanitized();
        telemetry.owner_peak_hour_offset = clamp_or_default(
            telemetry.owner_peak_hour_offset,
            OWNER_PEAK_OFFSET_RANGE.0,
            OWNER_PEAK_OFFSET_RANGE.1,
            0.0,
        );
        let guide = estimate_bio_guide(&BioGuideInput {
            body_fat: clean_state.body_fat,
            trust: clean_state.trust,
            bmr_per_hour: telemetry.bmr_per_hour,
            daily_active_kcal: telemetry.daily_active_kcal,
            tuning: clean_tuning,
            ..BioGuideInput::default()
        });
        Self {
            state: clean_state,
            override_banner: clean_tuning.override_banner(),
            tuning: clean_tuning,
            telemetry,
            guide,
        }
    }
}

/// 生物共振调试面板回传给运行时的用户操作（与 GUI 控件解耦）。
#[derive(Debug, Clone, PartialEq)]
pub enum BioDebugAction {
    /// 分区 1：提交状态直写。
    ApplyState(BioStateWrite),
    /// 分区 2：提交仅内存 `BioTuning` 覆盖。
    ApplyTuning(BioTuning),
    /// 分区 2：点击快捷成长节奏档位。
    SetGrowthPacePreset(GrowthPacePreset),
    /// 分区 2：一键恢复全部 `BioTuning` 默认值。
    ResetTuning,
    /// 分区 3：触发时间快进或离线场景模拟。
    FastForward(BioTimeStep),
}

fn clamp_or_default(value: f32, min: f32, max: f32, default: f32) -> f32 {
    if value.is_finite() {
        value.clamp(min, max)
    } else {
        default
    }
}
