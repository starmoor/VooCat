//! 仅驻留内存的生物共振计算参数临时覆盖结构：提供预设档位、正数/区间防除零校验与审计差异生成。

use super::audit::{BioAuditEntry, BioAuditEvent, BioAuditField};

/// 顶部覆盖提醒文案：醒目标示当前参数仅在内存中临时覆盖、永不落盘。
pub const BIO_TUNING_OVERRIDE_BANNER: &str = "⚠️ 参数已临时覆盖（未落盘）";

/// 默认成长节奏倍率（桌宠收获感档）。
pub const DEFAULT_GROWTH_PACE: f32 = 5.0;
/// 允许的成长节奏闭区间（严格正数防除零）。
pub const GROWTH_PACE_RANGE: (f32, f32) = (0.25, 50.0);

/// 默认囤脂基准汇率（`1.0×` 下 `90.0 kcal = +1.0 body_fat`）。
pub const DEFAULT_FAT_GAIN_KCAL_BASE: f32 = 90.0;
/// 囤脂基准汇率合法闭区间（严格正数防除零）。
pub const FAT_GAIN_KCAL_BASE_RANGE: (f32, f32) = (10.0, 500.0);

/// 默认燃脂基准汇率（`1.0×` 下 `120.0 kcal = -1.0 body_fat`）。
pub const DEFAULT_FAT_BURN_KCAL_BASE: f32 = 120.0;
/// 燃脂基准汇率合法闭区间（严格正数防除零）。
pub const FAT_BURN_KCAL_BASE_RANGE: (f32, f32) = (10.0, 500.0);

/// 默认糖原缓冲死区半宽（`±25.0 kcal`）。
pub const DEFAULT_ENERGY_DEADZONE_KCAL: f32 = 25.0;
/// 死区宽度合法闭区间。
pub const ENERGY_DEADZONE_KCAL_RANGE: (f32, f32) = (0.0, 150.0);

/// 默认主食胃满拒食阈值。
pub const DEFAULT_MEAL_REFUSE_FULLNESS: f32 = 0.80;
/// 主食拒食阈值合法闭区间。
pub const MEAL_REFUSE_FULLNESS_RANGE: (f32, f32) = (0.30, 1.0);

/// 默认零食犯腻拒食阈值。
pub const DEFAULT_TREAT_REFUSE_SATIATION: f32 = 0.92;
/// 零食拒食阈值合法闭区间。
pub const TREAT_REFUSE_SATIATION_RANGE: (f32, f32) = (0.30, 1.0);

/// 默认舒适区连抚社交电量基础耗速（`/s`）。
pub const DEFAULT_SOCIAL_BATTERY_DRAIN_PER_SEC: f32 = 0.025;
/// 社交电量基础耗速合法闭区间（严格正数）。
pub const SOCIAL_BATTERY_DRAIN_RANGE: (f32, f32) = (0.001, 0.25);

/// 手动覆盖单日信任增量上限的合法闭区间（严格正数防除零）。
pub const TRUST_DAILY_CAP_OVERRIDE_RANGE: (f32, f32) = (0.5, 50.0);

const FLOAT_EPS: f32 = 1e-4;

/// 调试面板内置的 `growth_pace` 快捷倍率档位。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GrowthPacePreset {
    /// 写实档 `1.0×`。
    Realistic,
    /// 温和档 `2.5×`。
    Gentle,
    /// 桌宠默认档 `5.0×`。
    Standard,
    /// 调试验收加速档 `20.0×`（仅内存覆盖，不进设置）。
    Turbo,
}

impl GrowthPacePreset {
    /// 全部快捷档位（按升序排列）。
    pub const ALL: [Self; 4] = [Self::Realistic, Self::Gentle, Self::Standard, Self::Turbo];

    /// 返回对应倍率数值。
    pub const fn multiplier(self) -> f32 {
        match self {
            Self::Realistic => 1.0,
            Self::Gentle => 2.5,
            Self::Standard => 5.0,
            Self::Turbo => 20.0,
        }
    }

    /// 返回稳定英文键名。
    pub const fn key(self) -> &'static str {
        match self {
            Self::Realistic => "realistic_1x",
            Self::Gentle => "gentle_2_5x",
            Self::Standard => "standard_5x",
            Self::Turbo => "turbo_20x",
        }
    }

    /// 返回调试按钮展示标签。
    pub const fn label(self) -> &'static str {
        match self {
            Self::Realistic => "1.0×",
            Self::Gentle => "2.5×",
            Self::Standard => "5.0×",
            Self::Turbo => "20.0×",
        }
    }

    /// 若给定倍率精确匹配某一快捷档，返回对应枚举。
    pub fn from_multiplier(value: f32) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|preset| (preset.multiplier() - value).abs() <= FLOAT_EPS)
    }
}

/// 单个 `BioTuning` 字段的校验失败记录。
#[derive(Debug, Clone, PartialEq)]
pub struct BioTuningViolation {
    /// 稳定英文字段键名。
    pub field: &'static str,
    /// 触发告警的原始值。
    pub actual: f32,
    /// 允许的合法闭区间 `[min, max]`。
    pub allowed: (f32, f32),
}

/// 仅驻留内存的生物共振计算参数临时覆盖结构（严禁序列化写入 `profile.json` 或 `settings.toml`）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BioTuning {
    /// L1 慢速养成转化倍率（默认 `5.0×`）。
    pub growth_pace: f32,
    /// 囤脂基准汇率（`1.0×` 下每 `+1.0 body_fat` 所需 `kcal`，默认 `90.0`）。
    pub fat_gain_kcal_base: f32,
    /// 燃脂基准汇率（`1.0×` 下每 `-1.0 body_fat` 所需赤字 `kcal`，默认 `120.0`）。
    pub fat_burn_kcal_base: f32,
    /// 能量结余糖原缓冲死区半宽（默认 `25.0 kcal`）。
    pub energy_deadzone_kcal: f32,
    /// 主食胃满拒食阈值（默认 `0.80`）。
    pub meal_refuse_fullness: f32,
    /// 零食犯腻拒食阈值（默认 `0.92`）。
    pub treat_refuse_satiation: f32,
    /// 舒适区连抚社交电量基础耗速（默认 `0.025/s`）。
    pub social_battery_drain_per_sec: f32,
    /// 可选的单日信任增量上限手动覆盖；`None` 时按 `growth_pace` 公式自动派生。
    pub trust_daily_cap_override: Option<f32>,
}

impl Default for BioTuning {
    fn default() -> Self {
        Self {
            growth_pace: DEFAULT_GROWTH_PACE,
            fat_gain_kcal_base: DEFAULT_FAT_GAIN_KCAL_BASE,
            fat_burn_kcal_base: DEFAULT_FAT_BURN_KCAL_BASE,
            energy_deadzone_kcal: DEFAULT_ENERGY_DEADZONE_KCAL,
            meal_refuse_fullness: DEFAULT_MEAL_REFUSE_FULLNESS,
            treat_refuse_satiation: DEFAULT_TREAT_REFUSE_SATIATION,
            social_battery_drain_per_sec: DEFAULT_SOCIAL_BATTERY_DRAIN_PER_SEC,
            trust_daily_cap_override: None,
        }
    }
}

impl BioTuning {
    /// 校验全部字段是否有限且位于合法闭区间内，返回全部越界项。
    pub fn validate(&self) -> Result<(), Vec<BioTuningViolation>> {
        let mut violations = Vec::new();
        check_range(
            "growth_pace",
            self.growth_pace,
            GROWTH_PACE_RANGE,
            &mut violations,
        );
        check_range(
            "fat_gain_kcal_base",
            self.fat_gain_kcal_base,
            FAT_GAIN_KCAL_BASE_RANGE,
            &mut violations,
        );
        check_range(
            "fat_burn_kcal_base",
            self.fat_burn_kcal_base,
            FAT_BURN_KCAL_BASE_RANGE,
            &mut violations,
        );
        check_range(
            "energy_deadzone_kcal",
            self.energy_deadzone_kcal,
            ENERGY_DEADZONE_KCAL_RANGE,
            &mut violations,
        );
        check_range(
            "meal_refuse_fullness",
            self.meal_refuse_fullness,
            MEAL_REFUSE_FULLNESS_RANGE,
            &mut violations,
        );
        check_range(
            "treat_refuse_satiation",
            self.treat_refuse_satiation,
            TREAT_REFUSE_SATIATION_RANGE,
            &mut violations,
        );
        check_range(
            "social_battery_drain_per_sec",
            self.social_battery_drain_per_sec,
            SOCIAL_BATTERY_DRAIN_RANGE,
            &mut violations,
        );
        if let Some(cap) = self.trust_daily_cap_override {
            check_range(
                "trust_daily_cap_override",
                cap,
                TRUST_DAILY_CAP_OVERRIDE_RANGE,
                &mut violations,
            );
        }
        if violations.is_empty() {
            Ok(())
        } else {
            Err(violations)
        }
    }

    /// 返回经过非有限回退与闭区间钳制的安全副本，确保下游永不发生除零或 `NaN` 扩散。
    pub fn sanitized(&self) -> Self {
        Self {
            growth_pace: sanitize_field(self.growth_pace, DEFAULT_GROWTH_PACE, GROWTH_PACE_RANGE),
            fat_gain_kcal_base: sanitize_field(
                self.fat_gain_kcal_base,
                DEFAULT_FAT_GAIN_KCAL_BASE,
                FAT_GAIN_KCAL_BASE_RANGE,
            ),
            fat_burn_kcal_base: sanitize_field(
                self.fat_burn_kcal_base,
                DEFAULT_FAT_BURN_KCAL_BASE,
                FAT_BURN_KCAL_BASE_RANGE,
            ),
            energy_deadzone_kcal: sanitize_field(
                self.energy_deadzone_kcal,
                DEFAULT_ENERGY_DEADZONE_KCAL,
                ENERGY_DEADZONE_KCAL_RANGE,
            ),
            meal_refuse_fullness: sanitize_field(
                self.meal_refuse_fullness,
                DEFAULT_MEAL_REFUSE_FULLNESS,
                MEAL_REFUSE_FULLNESS_RANGE,
            ),
            treat_refuse_satiation: sanitize_field(
                self.treat_refuse_satiation,
                DEFAULT_TREAT_REFUSE_SATIATION,
                TREAT_REFUSE_SATIATION_RANGE,
            ),
            social_battery_drain_per_sec: sanitize_field(
                self.social_battery_drain_per_sec,
                DEFAULT_SOCIAL_BATTERY_DRAIN_PER_SEC,
                SOCIAL_BATTERY_DRAIN_RANGE,
            ),
            trust_daily_cap_override: self.trust_daily_cap_override.map(|cap| {
                sanitize_field(
                    cap,
                    derived_trust_daily_cap(DEFAULT_GROWTH_PACE),
                    TRUST_DAILY_CAP_OVERRIDE_RANGE,
                )
            }),
        }
    }

    /// 就地执行安全钳制。
    pub fn sanitize(&mut self) {
        *self = self.sanitized();
    }

    /// 应用快捷节奏档位。
    pub fn apply_pace_preset(&mut self, preset: GrowthPacePreset) {
        self.growth_pace = preset.multiplier();
    }

    /// 一键恢复全部参数为默认值。
    pub fn reset_to_default(&mut self) {
        *self = Self::default();
    }

    /// 判断当前是否偏离默认值（处于临时内存覆盖态）。
    pub fn is_overridden(&self) -> bool {
        let base = Self::default();
        let clean = self.sanitized();
        !approx_eq(clean.growth_pace, base.growth_pace)
            || !approx_eq(clean.fat_gain_kcal_base, base.fat_gain_kcal_base)
            || !approx_eq(clean.fat_burn_kcal_base, base.fat_burn_kcal_base)
            || !approx_eq(clean.energy_deadzone_kcal, base.energy_deadzone_kcal)
            || !approx_eq(clean.meal_refuse_fullness, base.meal_refuse_fullness)
            || !approx_eq(clean.treat_refuse_satiation, base.treat_refuse_satiation)
            || !approx_eq(
                clean.social_battery_drain_per_sec,
                base.social_battery_drain_per_sec,
            )
            || clean.trust_daily_cap_override.is_some()
    }

    /// 若当前处于临时覆盖态，返回调试面板顶部警示文案；否则返回 `None`。
    pub fn override_banner(&self) -> Option<&'static str> {
        self.is_overridden().then_some(BIO_TUNING_OVERRIDE_BANNER)
    }

    /// 当前生效的囤脂汇率（`kcal` per `+1.0 body_fat`）。
    pub fn effective_fat_gain_kcal_per_unit(&self) -> f32 {
        let clean = self.sanitized();
        clean.fat_gain_kcal_base / clean.growth_pace
    }

    /// 当前生效的燃脂汇率（赤字 `kcal` per `-1.0 body_fat`）。
    pub fn effective_fat_burn_kcal_per_unit(&self) -> f32 {
        let clean = self.sanitized();
        clean.fat_burn_kcal_base / clean.growth_pace
    }

    /// 当前生效的 24h 增脂安全上限（`min(3.5 * sqrt(growth_pace), 7.5)`）。
    pub fn effective_daily_fat_gain_cap(&self) -> f32 {
        let pace = self.sanitized().growth_pace;
        (3.5 * pace.sqrt()).min(7.5)
    }

    /// 当前生效的 24h 减脂安全上限（正值，`min(2.5 * sqrt(growth_pace), 5.0)`）。
    pub fn effective_daily_fat_loss_cap(&self) -> f32 {
        let pace = self.sanitized().growth_pace;
        (2.5 * pace.sqrt()).min(5.0)
    }

    /// 当前生效的单日信任增量上限（优先取手动覆盖值，否则按 `(2.5 * sqrt(growth_pace)).clamp(2.5, 5.5)`）。
    pub fn effective_trust_daily_cap(&self) -> f32 {
        let clean = self.sanitized();
        clean
            .trust_daily_cap_override
            .unwrap_or_else(|| derived_trust_daily_cap(clean.growth_pace))
    }

    /// 生成参数临时覆盖的 `target = "bio"` 审计日志；若未发生实际变更则返回 `None`。
    pub fn build_override_audit(&self, next: &Self, reason: &str) -> Option<BioAuditEntry> {
        let prev = self.sanitized();
        let curr = next.sanitized();
        let mut entry = BioAuditEntry::new(BioAuditEvent::DebugTuningOverride, reason);
        let mut changed = false;

        changed |= push_if_changed(
            &mut entry,
            "growth_pace",
            prev.growth_pace,
            curr.growth_pace,
            1,
        );
        changed |= push_if_changed(
            &mut entry,
            "fat_gain_kcal_base",
            prev.fat_gain_kcal_base,
            curr.fat_gain_kcal_base,
            1,
        );
        changed |= push_if_changed(
            &mut entry,
            "fat_burn_kcal_base",
            prev.fat_burn_kcal_base,
            curr.fat_burn_kcal_base,
            1,
        );
        changed |= push_if_changed(
            &mut entry,
            "energy_deadzone_kcal",
            prev.energy_deadzone_kcal,
            curr.energy_deadzone_kcal,
            1,
        );
        changed |= push_if_changed(
            &mut entry,
            "meal_refuse_fullness",
            prev.meal_refuse_fullness,
            curr.meal_refuse_fullness,
            2,
        );
        changed |= push_if_changed(
            &mut entry,
            "treat_refuse_satiation",
            prev.treat_refuse_satiation,
            curr.treat_refuse_satiation,
            2,
        );
        changed |= push_if_changed(
            &mut entry,
            "social_battery_drain_per_sec",
            prev.social_battery_drain_per_sec,
            curr.social_battery_drain_per_sec,
            3,
        );
        changed |= push_if_changed(
            &mut entry,
            "trust_daily_cap",
            prev.effective_trust_daily_cap(),
            curr.effective_trust_daily_cap(),
            2,
        );

        if !changed {
            return None;
        }
        Some(entry.with_field(BioAuditField::bool("persisted", false)))
    }

    /// 生成「一键恢复默认」的 `target = "bio"` 审计日志；若原本已是默认值则返回 `None`。
    pub fn build_reset_audit(&self, reason: &str) -> Option<BioAuditEntry> {
        if !self.is_overridden() {
            return None;
        }
        let prev = self.sanitized();
        let default = Self::default();
        let mut entry = BioAuditEntry::new(BioAuditEvent::DebugTuningReset, reason);
        let _ = push_if_changed(
            &mut entry,
            "growth_pace",
            prev.growth_pace,
            default.growth_pace,
            1,
        );
        let _ = push_if_changed(
            &mut entry,
            "trust_daily_cap",
            prev.effective_trust_daily_cap(),
            default.effective_trust_daily_cap(),
            2,
        );
        Some(entry.with_field(BioAuditField::bool("persisted", false)))
    }
}

/// 按 Phase 2 §5.1 公式计算由 `growth_pace` 派生的单日信任增量上限。
pub fn derived_trust_daily_cap(growth_pace: f32) -> f32 {
    let pace = sanitize_field(growth_pace, DEFAULT_GROWTH_PACE, GROWTH_PACE_RANGE);
    (2.5 * pace.sqrt()).clamp(2.5, 5.5)
}

fn check_range(
    field: &'static str,
    actual: f32,
    allowed: (f32, f32),
    out: &mut Vec<BioTuningViolation>,
) {
    if !actual.is_finite() || actual < allowed.0 || actual > allowed.1 {
        out.push(BioTuningViolation {
            field,
            actual,
            allowed,
        });
    }
}

fn sanitize_field(value: f32, default: f32, range: (f32, f32)) -> f32 {
    if !value.is_finite() {
        default
    } else {
        value.clamp(range.0, range.1)
    }
}

fn approx_eq(a: f32, b: f32) -> bool {
    (a - b).abs() <= FLOAT_EPS
}

fn push_if_changed(
    entry: &mut BioAuditEntry,
    key: &str,
    before: f32,
    after: f32,
    precision: u8,
) -> bool {
    if approx_eq(before, after) {
        return false;
    }
    entry
        .fields
        .push(BioAuditField::transition(key, before, after, precision));
    true
}
