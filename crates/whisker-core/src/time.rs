//! 时间约定：内核只认两种毫秒数，进程内单调时钟和墙钟。间隔与超时用前者，落盘和时间语义用后者。
//! 本地时区偏移由平台层提供，内核自己不算时区。

use std::time::{Instant, SystemTime, UNIX_EPOCH};

/// 单调毫秒，自进程启动起算。只用于间隔与超时，不跨进程比较。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct MonoMs(pub u64);

/// 墙钟毫秒，UTC epoch 起点。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct UnixMs(pub u64);

impl UnixMs {
    pub const fn saturating_sub(self, other: UnixMs) -> UnixMs {
        UnixMs(self.0.saturating_sub(other.0))
    }

    pub const fn plus_secs(self, secs: u64) -> UnixMs {
        UnixMs(self.0.saturating_add(secs.saturating_mul(1000)))
    }
}

/// 本地日，`YYYYMMDD` 整数。做文件名与区间比较。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LocalDay(pub u32);

impl LocalDay {
    /// 展示成 `2026-12-15`。
    pub fn dashed(self) -> String {
        format!(
            "{:04}-{:02}-{:02}",
            self.0 / 10_000,
            self.0 / 100 % 100,
            self.0 % 100
        )
    }

    /// 换算成自 `1970-01-01` 起的天数（可用于跨月/跨年日期差计算）。
    pub fn epoch_days(self) -> i64 {
        days_from_civil(i64::from(self.0 / 10_000), self.0 / 100 % 100, self.0 % 100)
    }

    /// 返回 ISO 星期编号（`1` = 周一、`7` = 周日）。
    pub fn weekday(self) -> u8 {
        // 1970-01-01（epoch_days = 0）为周四（ISO 4）。
        ((self.epoch_days() + 3).rem_euclid(7) + 1) as u8
    }
}

/// 本地时刻，自本地零点起的秒数，范围 0..86400。早上、午饭点这类时间语义全靠它。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LocalTime(pub u32);

/// 把墙钟毫秒按给定偏移拆成本地日与本地时刻。偏移单位秒，由平台层按该时刻的夏令时规则给出。
/// 公历 `9999-12-31T23:59:59` 对应的 Unix 秒数，避免 `LocalDay` 的 `y * 10_000` 溢出或超过四位年份。
const MAX_LOCAL_SECS: i64 = 253_402_300_799;

pub fn local_parts(unix: UnixMs, offset_secs: i32) -> (LocalDay, LocalTime) {
    let base = (unix.0 / 1000).min(MAX_LOCAL_SECS as u64) as i64;
    let local = base
        .saturating_add(i64::from(offset_secs))
        .min(MAX_LOCAL_SECS);
    let days = local.div_euclid(86_400);
    let tod = local.rem_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    (
        LocalDay(y.clamp(0, 9999) as u32 * 10_000 + m * 100 + d),
        LocalTime(tod as u32),
    )
}

/// 公历年月日换算成自 `1970-01-01` 起的天数。Howard Hinnant 的 `days_from_civil`。
pub fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = y - i64::from(m <= 2);
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let m = i64::from(m);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + i64::from(d) - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}

/// 自 1970-01-01 起的天数换算成公历年月日。Howard Hinnant 的 `civil_from_days`。
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// 进程唯一时钟。墙钟由启动时刻加单调流逝推算，系统时间被回拨也不会让内核看到时间倒流。
#[derive(Debug, Clone)]
pub struct Clock {
    start: Instant,
    unix_at_start: UnixMs,
}

impl Default for Clock {
    fn default() -> Self {
        Self::new()
    }
}

impl Clock {
    pub fn new() -> Self {
        let unix_at_start = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        Self {
            start: Instant::now(),
            unix_at_start: UnixMs(unix_at_start),
        }
    }

    /// 把起点往回拨，像是进程已经跑了这么久。单调时刻与墙钟一起挪。
    /// 给别的 crate 的测试与事件回放用，正式运行不调。别拨得比开机时间还久，Instant 减不过去。
    pub fn aged(self, elapsed: MonoMs) -> Clock {
        Clock {
            start: self.start - std::time::Duration::from_millis(elapsed.0),
            unix_at_start: UnixMs(self.unix_at_start.0.saturating_sub(elapsed.0)),
        }
    }

    pub fn mono(&self) -> MonoMs {
        MonoMs(self.start.elapsed().as_millis().min(u128::from(u64::MAX)) as u64)
    }

    pub fn unix(&self) -> UnixMs {
        UnixMs(self.unix_at_start.0.saturating_add(self.mono().0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // 2026-12-14 16:30:00 UTC，对应北京时间 12-15 00:30。
    const BEIJING_MIDNIGHT: UnixMs = UnixMs(1_797_265_800_000);

    #[test]
    fn offset_pushes_day_forward() {
        let (day, tod) = local_parts(BEIJING_MIDNIGHT, 8 * 3600);
        assert_eq!(day, LocalDay(20_261_215));
        assert_eq!(tod, LocalTime(1800));
        assert_eq!(day.dashed(), "2026-12-15");
    }

    #[test]
    fn zero_offset_keeps_utc_day() {
        let (day, tod) = local_parts(BEIJING_MIDNIGHT, 0);
        assert_eq!(day, LocalDay(20_261_214));
        assert_eq!(tod, LocalTime(59_400));
    }

    #[test]
    fn negative_offset_pulls_day_back() {
        // 2026-12-15 02:00:00 UTC，在 UTC-5 还是 12-14 晚上。
        let unix = BEIJING_MIDNIGHT.plus_secs(9 * 3600 + 1800);
        let (day, _) = local_parts(unix, -5 * 3600);
        assert_eq!(day, LocalDay(20_261_214));
    }

    #[test]
    fn clock_never_goes_back() {
        let c = Clock::new();
        let a = c.unix();
        let b = c.unix();
        assert!(b >= a);
        assert!(c.mono() <= c.mono());
    }

    #[test]
    fn local_day_weekday_matches_iso_and_leap_days() {
        let cases = [
            (19_691_228, 7),
            (19_691_231, 3),
            (19_700_101, 4),
            (19_700_105, 1),
            (20_000_229, 2),
            (20_240_229, 4),
            (20_261_218, 5),
            (20_261_219, 6),
            (20_261_220, 7),
            (20_261_221, 1),
        ];
        for (ymd, expected) in cases {
            assert_eq!(LocalDay(ymd).weekday(), expected, "ymd={ymd}");
        }
        assert_eq!(
            LocalDay(20_261_231).epoch_days() + 1,
            LocalDay(20_270_101).epoch_days()
        );
    }
}

#[cfg(test)]
mod overflow_tests {
    use super::*;

    #[test]
    fn local_parts_clamps_u64_max() {
        let (day, tod) = local_parts(UnixMs(u64::MAX), 0);
        assert!(day.0 > 0);
        assert!(tod.0 < 86_400);
    }
}
