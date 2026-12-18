//! 手动定时提醒的调度模式定义（周期 / 每天定点 / 单次定点）。

use crate::time::LocalDay;

/// 定时提醒的调度模式（周期 / 每天定点 / 单次定点）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReminderSchedule {
    /// 每隔 `every_ms` 毫秒在本地 `[from_secs, to_secs)` 时间窗内提醒（首尾相等不限）。
    Interval {
        every_ms: u64,
        from_secs: u32,
        to_secs: u32,
    },
    /// 每天在本地 `at_secs`（`0..86_400`）触发一次，当日已过则顺延次日。
    Daily { at_secs: u32 },
    /// 在指定墙钟 `at_unix_ms` 单次触发一次，确认完成后不再重复。
    Once { at_unix_ms: u64, done: bool },
}

pub(super) const DAILY_MARKER: u32 = u32::MAX;
pub(super) const ONCE_MARKER: u32 = u32::MAX - 1;
pub(super) const DAILY_GRACE_SECS: u32 = 60;
/// 单次定点提醒错过后的补弹宽限上限（7 天，与已完成单次提醒的自动清理保留窗口对齐）。
pub const ONCE_CATCHUP_GRACE_MS: u64 = 7 * 24 * 60 * 60 * 1000;

/// 用户手动设的定时提醒（兼容既有 5 字段布局，并携带可选持久化触发基线与调度开关）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reminder {
    pub id: String,
    pub text: String,
    /// 周期模式为间隔毫秒；单次模式存放目标 `at_unix_ms`；每天定点模式为 `0`。
    pub every_ms: u64,
    /// 周期模式为起始秒；每天定点为触发秒；单次模式 `0` 未完成 / `1` 已完成。
    pub from_secs: u32,
    /// 周期模式为结束秒；`u32::MAX` 表示每天定点，`u32::MAX - 1` 表示单次定点。
    pub to_secs: u32,
    /// 上次触发或确认的墙钟毫秒（周期提醒重启基线）。
    pub last_fired_ms: Option<u64>,
    /// 上次触发或确认的本地日期（每日提醒防宽限窗内重启同日重弹）。
    pub last_fired_day: Option<LocalDay>,
    /// 是否启用该提醒；为 `false` 时 `Mind` 跳过触发。
    pub enabled: bool,
    /// 重复星期位掩码（位 `d - 1` 对应 ISO 星期 `d` ∈ `1..=7`，`1` = 周一、`7` = 周日）。
    /// `None` 或 `Some(0)` 表示每天触发；**仅对 `Daily` 生效**，`Once` 与 `Interval` 忽略。
    pub weekdays: Option<u8>,
    /// 稍后提醒到期墙钟毫秒：`now < u` 时暂缓触发，`now >= u` 时允许补弹一次，确认后清除。
    pub snooze_until_ms: Option<u64>,
}

impl Reminder {
    /// 按调度模式构造提醒（默认启用、不限星期、无稍后提醒）。
    pub fn with_schedule(id: String, text: String, schedule: ReminderSchedule) -> Self {
        let (every_ms, from_secs, to_secs) = match schedule {
            ReminderSchedule::Interval {
                every_ms,
                from_secs,
                to_secs,
            } => (every_ms, from_secs, to_secs),
            ReminderSchedule::Daily { at_secs } => (0, at_secs % 86_400, DAILY_MARKER),
            ReminderSchedule::Once { at_unix_ms, done } => {
                (at_unix_ms, u32::from(done), ONCE_MARKER)
            }
        };
        Self {
            id,
            text,
            every_ms,
            from_secs,
            to_secs,
            last_fired_ms: None,
            last_fired_day: None,
            enabled: true,
            weekdays: None,
            snooze_until_ms: None,
        }
    }

    /// 附加持久化的触发基线状态。
    pub fn with_state(
        mut self,
        last_fired_ms: Option<u64>,
        last_fired_day: Option<LocalDay>,
    ) -> Self {
        self.last_fired_ms = last_fired_ms;
        self.last_fired_day = last_fired_day;
        self
    }

    /// 设置是否启用该提醒。
    pub fn with_enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// 设置重复星期集合（ISO `1..=7`）；`None` 或过滤后为空时按每天触发，仅对 `Daily` 生效。
    pub fn with_weekdays(mut self, weekdays: Option<&[u8]>) -> Self {
        let mask = weekdays.map_or(0u8, |days| {
            days.iter()
                .filter(|&&d| (1..=7).contains(&d))
                .fold(0u8, |acc, &d| acc | (1u8 << (d - 1)))
        });
        self.weekdays = (mask != 0).then_some(mask);
        self
    }

    /// 设置稍后提醒到期墙钟毫秒（`Some(0)` 视为未设置）。
    pub fn with_snooze_until(mut self, snooze_until_ms: Option<u64>) -> Self {
        self.snooze_until_ms = snooze_until_ms.filter(|&ms| ms > 0);
        self
    }

    /// 检查给定 ISO 星期（`1..=7`）是否命中重复星期集合（`None` 或 `Some(0)` 恒返回 `true`）。
    pub(super) fn matches_weekday(&self, weekday: u8) -> bool {
        match self.weekdays.filter(|&m| m != 0) {
            None => true,
            Some(mask) => (1..=7).contains(&weekday) && (mask & (1u8 << (weekday - 1))) != 0,
        }
    }

    /// 解析当前提醒的调度模式。
    pub fn schedule(&self) -> ReminderSchedule {
        match self.to_secs {
            DAILY_MARKER => ReminderSchedule::Daily {
                at_secs: self.from_secs % 86_400,
            },
            ONCE_MARKER => ReminderSchedule::Once {
                at_unix_ms: self.every_ms,
                done: self.from_secs != 0,
            },
            _ => ReminderSchedule::Interval {
                every_ms: self.every_ms,
                from_secs: self.from_secs,
                to_secs: self.to_secs,
            },
        }
    }
}
