//! Phase 2 T6 生理调试面板纯契约入口：汇总状态直写、仅内存 `BioTuning` 覆盖、计算型指南估算器与 `target = "bio"` 审计日志契约。
//! 子模块导航：审计日志契约与有界缓冲 `audit`、计算型指南天数估算器 `estimator`、四分区快照与面板动作 `snapshot`、仅内存参数覆盖与防除零校验 `tuning`。

pub mod audit;
pub mod estimator;
pub mod snapshot;
pub mod tuning;

#[cfg(test)]
mod tests;

pub use audit::{
    BIO_LOG_TARGET, BioAuditEntry, BioAuditEvent, BioAuditField, BioAuditRing, BioAuditValue,
    BioLogLevel, MAX_RECENT_BIO_LOGS,
};
pub use estimator::{
    BELLY_UNLOCK_TRUST, BioGuideEstimate, BioGuideInput, CHUBBY_BODY_FAT,
    DEFAULT_GUIDE_DIET_DEFICIT_KCAL, DEFAULT_GUIDE_EXTRA_TREATS_PER_DAY, DEFAULT_MEAL_KCAL,
    DEFAULT_TREAT_TUBE_KCAL, EstimateDays, ROUND_ZONE_BODY_FAT, SLIM_TARGET_BODY_FAT,
    estimate_bio_guide, estimate_fat_gain_days, estimate_fat_loss_days, estimate_trust_unlock_days,
};
pub use snapshot::{
    BioDebugAction, BioDebugSnapshot, BioStateWrite, BioTelemetrySnapshot, BioTimeStep,
    ENERGY_BALANCE_RANGE, OWNER_PEAK_OFFSET_RANGE, PLAY_HABIT_RANGE, PlayHabitsSnapshot,
};
pub use tuning::{
    BIO_TUNING_OVERRIDE_BANNER, BioTuning, BioTuningViolation, DEFAULT_ENERGY_DEADZONE_KCAL,
    DEFAULT_FAT_BURN_KCAL_BASE, DEFAULT_FAT_GAIN_KCAL_BASE, DEFAULT_GROWTH_PACE,
    DEFAULT_MEAL_REFUSE_FULLNESS, DEFAULT_SOCIAL_BATTERY_DRAIN_PER_SEC,
    DEFAULT_TREAT_REFUSE_SATIATION, ENERGY_DEADZONE_KCAL_RANGE, FAT_BURN_KCAL_BASE_RANGE,
    FAT_GAIN_KCAL_BASE_RANGE, GROWTH_PACE_RANGE, GrowthPacePreset, MEAL_REFUSE_FULLNESS_RANGE,
    SOCIAL_BATTERY_DRAIN_RANGE, TREAT_REFUSE_SATIATION_RANGE, TRUST_DAILY_CAP_OVERRIDE_RANGE,
    derived_trust_daily_cap,
};
