//! 本地时区：按给定墙钟时刻算偏移，夏令时交给系统，不自己维护时区表。

use whisker_core::time::UnixMs;
use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows::Win32::System::Time::{
    DYNAMIC_TIME_ZONE_INFORMATION, FileTimeToSystemTime, GetDynamicTimeZoneInformation,
    SystemTimeToFileTime, SystemTimeToTzSpecificLocalTimeEx, TIME_ZONE_ID_INVALID,
};

/// FILETIME 是自 1601-01-01 起的 100 纳秒计数，与 Unix epoch 相差这么多。
const UNIX_TO_FILETIME_100NS: u64 = 116_444_736_000_000_000;

/// 系统调用失败时退回 UTC，不让时区问题拖垮调用方。
pub fn local_offset_secs(unix: UnixMs) -> i32 {
    try_offset(unix).unwrap_or(0)
}

fn try_offset(unix: UnixMs) -> Option<i32> {
    let ticks = unix
        .0
        .checked_mul(10_000)?
        .checked_add(UNIX_TO_FILETIME_100NS)?;
    let utc_ft = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    // SAFETY: 全部入参都是指向本栈帧有效内存的指针，结构体已零初始化。
    unsafe {
        let mut utc = SYSTEMTIME::default();
        FileTimeToSystemTime(&utc_ft, &mut utc).ok()?;
        let mut tz = DYNAMIC_TIME_ZONE_INFORMATION::default();
        // 拿不到时区时结构体还是零，接着算出来的偏移恰好也是零。结果一样，但那是指针没填上，
        // 不是真的在零时区，按失败走，别让它冒充成功。
        if GetDynamicTimeZoneInformation(&mut tz) == TIME_ZONE_ID_INVALID {
            return None;
        }
        let mut local = SYSTEMTIME::default();
        SystemTimeToTzSpecificLocalTimeEx(Some(&tz), &utc, &mut local).ok()?;
        let mut local_ft = FILETIME::default();
        SystemTimeToFileTime(&local, &mut local_ft).ok()?;
        let diff_100ns = filetime_u64(local_ft) as i64 - filetime_u64(utc_ft) as i64;
        Some((diff_100ns / 10_000_000) as i32)
    }
}

fn filetime_u64(ft: FILETIME) -> u64 {
    (u64::from(ft.dwHighDateTime) << 32) | u64::from(ft.dwLowDateTime)
}
