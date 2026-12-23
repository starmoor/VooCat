//! 主人作息昼夜偏移模型（Phase 2 Track 5）：按日统计活跃小时循环均值并经慢速 EMA 温和微调昼夜有效小时，永不颠倒基础生物钟。

use std::f64::consts::TAU;

use crate::time::{LocalDay, LocalTime};

/// 主人作息相位偏移下限（早起型，-2.5 小时）。
pub const OWNER_PEAK_OFFSET_MIN_HOURS: f32 = -2.5;
/// 主人作息相位偏移上限（夜猫子型，+2.5 小时）。
pub const OWNER_PEAK_OFFSET_MAX_HOURS: f32 = 2.5;
/// 每日慢速 EMA 更新系数（半衰期约 14 天）。
pub const OWNER_PEAK_EMA_ALPHA: f32 = 0.05;
/// 标准白昼中性活跃中心参考小时（15:00，对应白天中性段 11:00–19:00 中点）。
pub const BASELINE_PEAK_HOUR: f32 = 15.0;
/// 循环均值合成向量长度下限，低于该值视为全天均匀无峰值而跳过当日更新。
const MIN_RESULTANT_NORM: f64 = 1e-6;

/// 跨日结算一次主人作息偏移时的结果快照。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CircadianUpdate {
    pub day: LocalDay,
    /// 当日主人活跃时刻的循环均值小时（`[0.0, 24.0)`）。
    pub mean_active_hour: f32,
    /// 当日相对基准作息的目标偏移（已钳制在 `[-2.5, +2.5]`）。
    pub target_offset_hours: f32,
    pub before_offset_hours: f32,
    pub after_offset_hours: f32,
}

impl CircadianUpdate {
    /// 格式化为 `target = "bio"` 紧凑键值日志行。
    pub fn format_bio_log(&self) -> String {
        format!(
            "event=circadian_update reason=daily_ema mean_hour={:.2} offset={:+.2}->{:+.2}({:+.3})",
            self.mean_active_hour,
            self.before_offset_hours,
            self.after_offset_hours,
            self.after_offset_hours - self.before_offset_hours
        )
    }
}

/// 主人作息相位跟踪器：持久字段仅 `owner_peak_hour_offset`，当日循环统计驻留内存。
#[derive(Debug, Clone, PartialEq)]
pub struct CircadianTracker {
    owner_peak_hour_offset: f32,
    active_day: Option<LocalDay>,
    sin_sum: f64,
    cos_sum: f64,
    weight_sum: f64,
}

impl Default for CircadianTracker {
    fn default() -> Self {
        Self::new()
    }
}

impl CircadianTracker {
    /// 创建偏移量为 `0.0` 小时的默认跟踪器。
    pub const fn new() -> Self {
        Self {
            owner_peak_hour_offset: 0.0,
            active_day: None,
            sin_sum: 0.0,
            cos_sum: 0.0,
            weight_sum: 0.0,
        }
    }

    /// 从存档恢复已持久化的 `owner_peak_hour_offset`，自动执行消毒清洗。
    pub fn from_offset(offset_hours: f32) -> Self {
        let mut tracker = Self::new();
        tracker.set_offset_hours(offset_hours);
        tracker
    }

    /// 清洗非法浮点并严格钳制到 `[-2.5, +2.5]` 小时。
    pub fn sanitize(&mut self) {
        self.owner_peak_hour_offset = clamp_offset(self.owner_peak_hour_offset);
        if !self.sin_sum.is_finite() || !self.cos_sum.is_finite() || !self.weight_sum.is_finite() {
            self.clear_daily_samples();
        }
    }

    /// 当前主人作息偏移小时数（`[-2.5, +2.5]`）。
    pub fn offset_hours(&self) -> f32 {
        clamp_offset(self.owner_peak_hour_offset)
    }

    /// 直接设置偏移小时数（经 `[-2.5, +2.5]` 清洗）。
    pub fn set_offset_hours(&mut self, offset_hours: f32) {
        self.owner_peak_hour_offset = clamp_offset(offset_hours);
    }

    /// 当日是否已有累计活跃样本。
    pub fn has_pending_samples(&self) -> bool {
        self.weight_sum > 0.0
    }

    /// 记录一次主人活跃采样（`local_hour` 取 `[0.0, 24.0)`，`weight > 0` 可表示持续分钟或事件权重）。
    /// 若 `day` 跨入新的一天，会先自动结算前一日的慢速 EMA 并返回结算快照。
    pub fn record_activity(
        &mut self,
        day: LocalDay,
        local_hour: f32,
        weight: f32,
    ) -> Option<CircadianUpdate> {
        let rolled = if self.active_day.is_some_and(|prev| prev != day) {
            self.commit_day()
        } else {
            None
        };
        if !local_hour.is_finite() || !weight.is_finite() || weight <= 0.0 {
            return rolled;
        }
        self.active_day = Some(day);
        let wrapped_hour = f64::from(local_hour).rem_euclid(24.0);
        let theta = wrapped_hour * (TAU / 24.0);
        let w = f64::from(weight);
        self.sin_sum += theta.sin() * w;
        self.cos_sum += theta.cos() * w;
        self.weight_sum += w;
        rolled
    }

    /// 按 `LocalTime` 记录一次单位权重的主人活跃采样。
    pub fn record_activity_time(
        &mut self,
        day: LocalDay,
        time: LocalTime,
        weight: f32,
    ) -> Option<CircadianUpdate> {
        let hour = (time.0.min(86_399) as f32) / 3600.0;
        self.record_activity(day, hour, weight)
    }

    /// 显式结算当前累计日的活跃小时循环均值并按 `alpha = 0.05/天` 更新偏移量。
    pub fn commit_day(&mut self) -> Option<CircadianUpdate> {
        let day = self.active_day?;
        let mean = circular_mean_hour(self.sin_sum, self.cos_sum, self.weight_sum);
        self.clear_daily_samples();
        let mean_active_hour = mean?;

        let before = self.offset_hours();
        let target = signed_hour_diff(mean_active_hour, BASELINE_PEAK_HOUR)
            .clamp(OWNER_PEAK_OFFSET_MIN_HOURS, OWNER_PEAK_OFFSET_MAX_HOURS);
        let after = clamp_offset(before + OWNER_PEAK_EMA_ALPHA * (target - before));
        self.owner_peak_hour_offset = after;

        Some(CircadianUpdate {
            day,
            mean_active_hour,
            target_offset_hours: target,
            before_offset_hours: before,
            after_offset_hours: after,
        })
    }

    /// 计算注入 `DayPhase` 判定前的有效浮点小时（`[0.0, 24.0)`）。
    /// 正偏移（晚睡型）将本地时刻向后平移，使傍晚与深夜阈值延后对应小时数。
    pub fn effective_hour_f32(&self, local_hour: f32) -> f32 {
        if !local_hour.is_finite() {
            return 12.0;
        }
        (local_hour - self.offset_hours()).rem_euclid(24.0)
    }

    /// 计算注入 `DayPhase::from_local_hour` 的有效整点小时（`0..=23`）。
    pub fn effective_local_hour(&self, local_hour: u8) -> u8 {
        let base = f32::from(local_hour % 24);
        let shifted = self.effective_hour_f32(base);
        (shifted.round() as u8) % 24
    }

    /// 由 `LocalTime` 计算注入 `DayPhase::from_local_hour` 的有效整点小时（`0..=23`）。
    pub fn effective_hour_from_time(&self, time: LocalTime) -> u8 {
        let hour = (time.0.min(86_399) as f32) / 3600.0;
        (self.effective_hour_f32(hour).floor() as u8) % 24
    }

    fn clear_daily_samples(&mut self) {
        self.active_day = None;
        self.sin_sum = 0.0;
        self.cos_sum = 0.0;
        self.weight_sum = 0.0;
    }
}

/// 在 24 小时圆周上计算有符号最短小时差 `target - reference`（落在 `[-12.0, 12.0)`）。
pub fn signed_hour_diff(target_hour: f32, reference_hour: f32) -> f32 {
    if !target_hour.is_finite() || !reference_hour.is_finite() {
        return 0.0;
    }
    (target_hour - reference_hour + 12.0).rem_euclid(24.0) - 12.0
}

fn circular_mean_hour(sin_sum: f64, cos_sum: f64, weight_sum: f64) -> Option<f32> {
    if !sin_sum.is_finite() || !cos_sum.is_finite() || !weight_sum.is_finite() || weight_sum <= 0.0
    {
        return None;
    }
    let norm = sin_sum.hypot(cos_sum) / weight_sum;
    if norm < MIN_RESULTANT_NORM {
        return None;
    }
    let angle = sin_sum.atan2(cos_sum);
    let hour = (angle * (24.0 / TAU)).rem_euclid(24.0);
    Some(hour as f32)
}

fn clamp_offset(hours: f32) -> f32 {
    if hours.is_finite() {
        hours.clamp(OWNER_PEAK_OFFSET_MIN_HOURS, OWNER_PEAK_OFFSET_MAX_HOURS)
    } else {
        0.0
    }
}
