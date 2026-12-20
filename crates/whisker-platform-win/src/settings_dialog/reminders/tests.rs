//! 设置面板「定时提醒」时间解析与输入校验单元测试。

use super::{
    REM_MODE_DAILY, REM_MODE_INTERVAL, REM_MODE_ONCE, parse_hhmm, parse_once_minutes,
    resolve_once_target, validate_new_reminder,
};

#[test]
fn parse_hhmm_accepts_ascii_and_fullwidth_colon() {
    assert_eq!(parse_hhmm("9:05"), Some((9, 5)));
    assert_eq!(parse_hhmm("09：30"), Some((9, 30)));
    assert_eq!(parse_hhmm("24:00"), None);
    assert_eq!(parse_hhmm("12:60"), None);
    assert_eq!(parse_hhmm("abc"), None);
}

#[test]
fn parse_once_minutes_accepts_common_suffixes() {
    assert_eq!(parse_once_minutes("15"), Some(15));
    assert_eq!(parse_once_minutes("30m"), Some(30));
    assert_eq!(parse_once_minutes("10分钟后"), Some(10));
    assert_eq!(parse_once_minutes("0"), None);
    assert_eq!(parse_once_minutes("abc"), None);
}

#[test]
fn resolve_once_target_handles_future_past_and_relative_minutes() {
    // UTC 10:00:00 (offset 0)
    let now_ms = 10 * 3600 * 1000;
    let (lbl_fut, ms_fut) = resolve_once_target("14:30", now_ms, 0).unwrap();
    assert_eq!(lbl_fut, "14:30");
    assert_eq!(ms_fut, now_ms + (4 * 3600 + 30 * 60) * 1000);

    let (lbl_past, ms_past) = resolve_once_target("09:00", now_ms, 0).unwrap();
    assert_eq!(lbl_past, "明天 09:00");
    assert_eq!(ms_past, now_ms + 23 * 3600 * 1000);

    let (lbl_rel, ms_rel) = resolve_once_target("30m", now_ms, 0).unwrap();
    assert_eq!(lbl_rel, "10:30");
    assert_eq!(ms_rel, now_ms + 30 * 60_000);
}

#[test]
fn validate_new_reminder_rejects_empty_and_trims_text() {
    let err = validate_new_reminder(REM_MODE_INTERVAL, "   ", "", "", "30", "", 0, 0).unwrap_err();
    assert!(err.contains("提醒内容"));
    let rem = validate_new_reminder(REM_MODE_INTERVAL, "  喝口水 \t", "", "", "45", "", 0, 0)
        .expect("应接受合法周期提醒");
    assert_eq!(rem.text, "喝口水");
    assert_eq!(rem.every_minutes, 45);
    assert_eq!((rem.from, rem.to), (None, None));
    assert_eq!(rem.weekdays, None);
}

#[test]
fn validate_new_reminder_checks_daily_weekdays_and_once_modes() {
    let daily = validate_new_reminder(REM_MODE_DAILY, " 晨会 ", "9：05", "", "", "", 0, 0).unwrap();
    assert_eq!(daily.text, "晨会");
    assert_eq!(daily.from.as_deref(), Some("daily:09:05"));
    assert_eq!(daily.to.as_deref(), Some("daily"));
    assert_eq!(daily.weekdays, None);

    let workdays =
        validate_new_reminder(REM_MODE_DAILY, "打卡", "09:00", "工作日", "", "", 0, 0).unwrap();
    assert_eq!(workdays.weekdays, Some(vec![1, 2, 3, 4, 5]));
    let custom =
        validate_new_reminder(REM_MODE_DAILY, "周会", "10:00", "1,3,5", "", "", 0, 0).unwrap();
    assert_eq!(custom.weekdays, Some(vec![1, 3, 5]));
    let every_day =
        validate_new_reminder(REM_MODE_DAILY, "喝水", "08:00", "每天", "", "", 0, 0).unwrap();
    assert_eq!(every_day.weekdays, None);
    let range =
        validate_new_reminder(REM_MODE_DAILY, "站会", "09:30", "mon-fri", "", "", 0, 0).unwrap();
    assert_eq!(range.weekdays, Some(vec![1, 2, 3, 4, 5]));
    for bad_days in ["0", "8", "5-1", "1,,3", "funday"] {
        let err = validate_new_reminder(REM_MODE_DAILY, "周会", "10:00", bad_days, "", "", 0, 0)
            .unwrap_err();
        assert!(err.contains("星期"), "非法星期 {bad_days} 应返回星期提示");
    }

    assert!(validate_new_reminder(REM_MODE_DAILY, "晨会", "", "", "", "", 0, 0).is_err());
    assert!(validate_new_reminder(REM_MODE_DAILY, "晨会", "24:00", "", "", "", 0, 0).is_err());

    let now_ms = 10 * 3600 * 1000;
    let once_at =
        validate_new_reminder(REM_MODE_ONCE, "开会", "14:30", "ignored", "", "", now_ms, 0)
            .expect("应接受 HH:MM");
    assert_eq!(once_at.from.as_deref(), Some("once:14:30"));
    assert_eq!(once_at.weekdays, None);
    let once_rel = validate_new_reminder(REM_MODE_ONCE, "开会", "30m", "", "", "", now_ms, 0)
        .expect("应接受 30m");
    assert_eq!(once_rel.from.as_deref(), Some("once:10:30"));
    assert_eq!(
        once_rel.to.as_deref(),
        Some(format!("once:{}", now_ms + 30 * 60_000)).as_deref()
    );
    assert!(validate_new_reminder(REM_MODE_ONCE, "开会", "10080m", "", "", "", now_ms, 0).is_ok());
    assert!(validate_new_reminder(REM_MODE_ONCE, "开会", "0m", "", "", "", now_ms, 0).is_err());
    assert!(validate_new_reminder(REM_MODE_ONCE, "开会", "10081m", "", "", "", now_ms, 0).is_err());
    assert!(validate_new_reminder(REM_MODE_ONCE, "开会", "bad", "", "", "", now_ms, 0).is_err());
}

#[test]
fn validate_new_reminder_checks_interval_and_window() {
    assert!(validate_new_reminder(REM_MODE_INTERVAL, "喝水", "", "", "1", "", 0, 0).is_ok());
    assert!(validate_new_reminder(REM_MODE_INTERVAL, "喝水", "", "", "1440", "   ", 0, 0).is_ok());
    assert!(validate_new_reminder(REM_MODE_INTERVAL, "喝水", "", "", "0", "", 0, 0).is_err());
    assert!(validate_new_reminder(REM_MODE_INTERVAL, "喝水", "", "", "1441", "", 0, 0).is_err());
    assert!(validate_new_reminder(REM_MODE_INTERVAL, "喝水", "", "", "abc", "", 0, 0).is_err());

    let ok_win =
        validate_new_reminder(REM_MODE_INTERVAL, "喝水", "", "", "30", "9：00-18:05", 0, 0)
            .expect("应接受兼容中文冒号的合法时段窗");
    assert_eq!(ok_win.from.as_deref(), Some("09:00"));
    assert_eq!(ok_win.to.as_deref(), Some("18:05"));

    for bad in [
        "abc",
        "25:00-09:00",
        "09:00-24:00",
        "09:00-",
        "09:00-12:00-18:00",
    ] {
        let err =
            validate_new_reminder(REM_MODE_INTERVAL, "喝水", "", "", "30", bad, 0, 0).unwrap_err();
        assert!(err.contains("09:00-18:00"), "非法时段 {bad} 应返回格式提示");
    }
}

#[test]
fn mode_switch_ignores_stale_fields_and_recovers_after_clear_refill() {
    use super::super::controls::{
        PAGE_COMPANION, PAGE_REMINDERS, rem_at_frame, visible_input_frame,
    };
    use super::super::{ID_REM_AT, ID_REM_DAYS, ID_REM_EVERY, ID_REM_WINDOW};

    let now_ms = 10 * 3600 * 1000;

    // 1. 连续切换 周期 -> 每天定点 -> 单次定点 -> 周期 时，各模式可见控件与时间框互不串扰。
    assert!(visible_input_frame(
        ID_REM_EVERY,
        PAGE_REMINDERS,
        PAGE_REMINDERS,
        REM_MODE_INTERVAL
    ));
    assert!(visible_input_frame(
        ID_REM_WINDOW,
        PAGE_REMINDERS,
        PAGE_REMINDERS,
        REM_MODE_INTERVAL
    ));
    assert!(!visible_input_frame(
        ID_REM_AT,
        PAGE_REMINDERS,
        PAGE_REMINDERS,
        REM_MODE_INTERVAL
    ));
    assert!(!visible_input_frame(
        ID_REM_DAYS,
        PAGE_REMINDERS,
        PAGE_REMINDERS,
        REM_MODE_INTERVAL
    ));
    assert!(!visible_input_frame(
        ID_REM_EVERY,
        PAGE_REMINDERS,
        PAGE_COMPANION,
        REM_MODE_INTERVAL
    ));

    assert!(visible_input_frame(
        ID_REM_AT,
        PAGE_REMINDERS,
        PAGE_REMINDERS,
        REM_MODE_DAILY
    ));
    assert!(visible_input_frame(
        ID_REM_DAYS,
        PAGE_REMINDERS,
        PAGE_REMINDERS,
        REM_MODE_DAILY
    ));
    assert!(!visible_input_frame(
        ID_REM_EVERY,
        PAGE_REMINDERS,
        PAGE_REMINDERS,
        REM_MODE_DAILY
    ));
    assert!(rem_at_frame(REM_MODE_DAILY).w >= 100);
    assert_eq!(
        rem_at_frame(REM_MODE_DAILY).w,
        rem_at_frame(REM_MODE_ONCE).w
    );

    assert!(visible_input_frame(
        ID_REM_AT,
        PAGE_REMINDERS,
        PAGE_REMINDERS,
        REM_MODE_ONCE
    ));
    assert!(!visible_input_frame(
        ID_REM_DAYS,
        PAGE_REMINDERS,
        PAGE_REMINDERS,
        REM_MODE_ONCE
    ));

    // 2. 切模式时残留的跨模式字段不会污染结果；先非法失败再清空重填可正常通过。
    assert!(
        validate_new_reminder(REM_MODE_DAILY, "站会", "bad", "bad-day", "0", "bad", 0, 0).is_err()
    );
    let daily = validate_new_reminder(
        REM_MODE_DAILY,
        "站会",
        "09:30",
        "1,3,5",
        "invalid-every",
        "invalid-window",
        0,
        0,
    )
    .expect("每天模式应忽略周期模式残留字段");
    assert_eq!(daily.from.as_deref(), Some("daily:09:30"));
    assert_eq!(daily.weekdays, Some(vec![1, 3, 5]));

    let once = validate_new_reminder(
        REM_MODE_ONCE,
        "交报告",
        "45m",
        "bad-day",
        "0",
        "bad-window",
        now_ms,
        0,
    )
    .expect("单次模式应忽略星期与周期残留字段");
    assert_eq!(once.from.as_deref(), Some("once:10:45"));
    assert_eq!(once.weekdays, None);

    let interval = validate_new_reminder(
        REM_MODE_INTERVAL,
        "活动颈椎",
        "bad-at",
        "bad-day",
        "60",
        "",
        now_ms,
        0,
    )
    .expect("切回周期并清空时段后应忽略定点残留字段");
    assert_eq!(interval.every_minutes, 60);
    assert_eq!(
        (interval.from, interval.to, interval.weekdays),
        (None, None, None)
    );
}
