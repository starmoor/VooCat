//! 手动定时提醒时长、时钟、重复日、本地日期与单次标签解析格式化单元测试。

use super::*;

#[test]
fn durations() {
    assert_eq!(parse_duration("45m"), Some(45 * 60_000));
    assert_eq!(parse_duration("2h"), Some(120 * 60_000));
    assert_eq!(parse_duration("90"), Some(90 * 60_000));
    assert_eq!(parse_duration("1h30m"), Some(90 * 60_000));
    assert_eq!(parse_duration(" 1H30M "), Some(90 * 60_000));
    assert_eq!(parse_duration("0"), None);
    // 缺数字、小数、带正负号、中间夹空格都不认，不猜用户的意思。
    assert_eq!(
        (
            parse_duration("abc"),
            parse_duration("1x"),
            parse_duration("m"),
            parse_duration("h30"),
            parse_duration("1.5h"),
            parse_duration("+45m"),
            parse_duration("1h 30m"),
            parse_duration("1h30"),
            parse_duration("45mm"),
        ),
        (None, None, None, None, None, None, None, None, None)
    );
    // 合法超大段累加不会 panic 溢出（检查 saturating/checked 路径）。
    assert_eq!(parse_duration("100001m"), None);
}

#[test]
fn clocks() {
    assert_eq!(parse_clock("9:00"), Some(9 * 3600));
    assert_eq!(parse_clock("09:30"), Some(9 * 3600 + 1800));
    assert_eq!(parse_clock(" 9:0 "), Some(9 * 3600));
    assert_eq!(parse_clock("24:00"), None);
    assert_eq!(parse_clock("9:60"), None);
    assert_eq!(parse_clock("nine"), None);
    // 缺小时、缺分钟、多一段都不认。
    assert_eq!(
        (parse_clock("9"), parse_clock(":30"), parse_clock("9:00:00")),
        (None, None, None)
    );
}

#[test]
fn parse_and_format_local_day_round_trip() {
    let day = LocalDay(20_261_218);
    let s = format_local_day(day);
    assert_eq!(s, "2026-12-18");
    assert_eq!(parse_local_day(&s), Some(day));
    assert_eq!(parse_local_day("2026-13-01"), None);
    assert_eq!(parse_local_day("bad"), None);
}

#[test]
fn text_becomes_one_clean_line() {
    assert_eq!(
        clean_text("  起来\r\n喝水\t 顺便走走 "),
        "起来 喝水 顺便走走"
    );
    // 退格键、换行转义不了终端：控制字符整个去掉，剩下的照留。
    assert_eq!(clean_text("看\u{1b}[31m远处\u{7f}\u{8}"), "看[31m远处");
    assert_eq!(clean_text("记\u{200B}\u{202E}得"), "记得");
    assert_eq!(clean_text(" \n\u{1} "), "");
    // 波斯语与表情里的连写符是要用的，留着。
    assert_eq!(clean_text("می\u{200C}روم"), "می\u{200C}روم");
    assert_eq!(
        clamp_text(&"长".repeat(MAX_TEXT_CHARS + 50))
            .chars()
            .count(),
        MAX_TEXT_CHARS
    );
}

#[test]
fn legacy_json_compat_and_default_fields_omitted() {
    let legacy = r#"{"id":"r1","text":"喝水","every_ms":60000,"from":null,"to":null}"#;
    let parsed: ReminderEntry = serde_json::from_str(legacy).unwrap();
    assert!(parsed.enabled);
    assert_eq!(parsed.weekdays, None);
    let dumped = serde_json::to_string(&parsed).unwrap();
    assert!(!dumped.contains("enabled"), "默认 true 应省略：{dumped}");
    assert!(!dumped.contains("weekdays"), "空 weekdays 应省略：{dumped}");

    let mut custom = ReminderEntry::new_daily("r2".into(), "晨会".into(), "09:30".into())
        .with_weekdays(Some(vec![5, 1, 3, 1, 0, 9]));
    custom.enabled = false;
    custom.snooze_until_ms = Some(1_800_000_000_000);
    let raw = serde_json::to_string(&custom).unwrap();
    assert!(raw.contains("\"enabled\":false"), "{raw}");
    assert!(raw.contains("\"weekdays\":[1,3,5]"), "{raw}");
    let core = custom.to_reminder();
    assert!(!core.enabled);
    assert_eq!(core.weekdays, Some(0b001_0101));
    assert_eq!(core.snooze_until_ms, Some(1_800_000_000_000));
}

#[test]
fn weekdays_normalize_parse_and_format() {
    assert_eq!(normalize_weekdays(&[]), None);
    assert_eq!(normalize_weekdays(&[0, 8, 9]), None);
    assert_eq!(normalize_weekdays(&[5, 2, 5, 1]), Some(vec![1, 2, 5]));
    assert_eq!(
        normalize_weekdays(&[7, 6, 5, 4, 3, 2, 1]),
        Some(vec![1, 2, 3, 4, 5, 6, 7])
    );

    assert_eq!(parse_weekdays("weekdays").unwrap(), vec![1, 2, 3, 4, 5]);
    assert_eq!(parse_weekdays("workdays").unwrap(), vec![1, 2, 3, 4, 5]);
    assert_eq!(parse_weekdays("工作日").unwrap(), vec![1, 2, 3, 4, 5]);
    assert_eq!(parse_weekdays("weekend").unwrap(), vec![6, 7]);
    assert_eq!(parse_weekdays("周末").unwrap(), vec![6, 7]);
    assert_eq!(parse_weekdays("daily").unwrap(), Vec::<u8>::new());
    assert_eq!(parse_weekdays("每天").unwrap(), Vec::<u8>::new());
    assert_eq!(parse_weekdays("1,3,5").unwrap(), vec![1, 3, 5]);
    assert_eq!(parse_weekdays("Mon,Wed,Fri").unwrap(), vec![1, 3, 5]);
    assert_eq!(parse_weekdays("mon-fri").unwrap(), vec![1, 2, 3, 4, 5]);
    assert_eq!(parse_weekdays("1-5,7").unwrap(), vec![1, 2, 3, 4, 5, 7]);
    for bad in ["", "  ", "0", "8", "5-1", "1,,3", "1-3-5", "funday"] {
        assert!(parse_weekdays(bad).is_err(), "应拒绝：{bad}");
    }

    assert_eq!(format_weekdays(&[]), "每天");
    assert_eq!(format_weekdays(&[1, 2, 3, 4, 5, 6, 7]), "每天");
    assert_eq!(format_weekdays(&[1, 2, 3, 4, 5]), "工作日");
    assert_eq!(format_weekdays(&[6, 7]), "周末");
    assert_eq!(format_weekdays(&[5, 1, 3]), "周一、三、五");
}

#[test]
fn format_once_label_handles_today_tomorrow_same_year_and_cross_year() {
    let offset = 8 * 3600;
    // 2026-12-18 10:00:00 +08:00 = 2026-12-18 02:00:00 UTC。
    let day_2026_12_18 = whisker_core::time::days_from_civil(2026, 12, 18) as u64;
    let ms = |days: u64, h: u64, m: u64| ((days * 86_400 + h * 3600 + m * 60) - 8 * 3600) * 1_000;
    let now = ms(day_2026_12_18, 10, 0);
    assert_eq!(
        format_once_label(ms(day_2026_12_18, 14, 30), now, offset),
        "今天 14:30"
    );
    assert_eq!(
        format_once_label(ms(day_2026_12_18 + 1, 9, 5), now, offset),
        "明天 09:05"
    );
    assert_eq!(
        format_once_label(ms(day_2026_12_18 - 1, 20, 0), now, offset),
        "12-17 20:00"
    );
    assert_eq!(
        format_once_label(ms(day_2026_12_18 + 5, 18, 0), now, offset),
        "12-23 18:00"
    );
    let day_2027_01_05 = whisker_core::time::days_from_civil(2027, 1, 5) as u64;
    assert_eq!(
        format_once_label(ms(day_2027_01_05, 8, 15), now, offset),
        "2027-01-05 08:15"
    );
    // 12-31 看 01-01 仍是「明天」。
    let day_2026_12_31 = whisker_core::time::days_from_civil(2026, 12, 31) as u64;
    assert_eq!(
        format_once_label(
            ms(day_2026_12_31 + 1, 0, 30),
            ms(day_2026_12_31, 23, 0),
            offset
        ),
        "明天 00:30"
    );
}

#[test]
fn view_window_at_formats_once_dynamically_and_preserves_other_modes() {
    let offset = 8 * 3600;
    let day = whisker_core::time::days_from_civil(2026, 12, 18) as u64;
    let ms = |d: u64, h: u64, m: u64| ((d * 86_400 + h * 3600 + m * 60) - 8 * 3600) * 1_000;
    let now = ms(day, 10, 0);

    let today = ReminderEntry::new_once(
        "o1".into(),
        "开会".into(),
        ms(day, 14, 30),
        "旧".into(),
        false,
    );
    assert_eq!(
        today.view_window_at(now, offset).as_deref(),
        Some("once:今天 14:30")
    );

    let tomorrow = ReminderEntry::new_once(
        "o2".into(),
        "体检".into(),
        ms(day + 1, 9, 5),
        "旧".into(),
        false,
    );
    assert_eq!(
        tomorrow.view_window_at(now, offset).as_deref(),
        Some("once:明天 09:05")
    );

    let later = ReminderEntry::new_once(
        "o3".into(),
        "汇报".into(),
        ms(day + 5, 18, 0),
        "旧".into(),
        true,
    );
    assert_eq!(
        later.view_window_at(now, offset).as_deref(),
        Some("once-done:12-23 18:00")
    );

    let daily = ReminderEntry::new_daily("d1".into(), "晨会".into(), "09:30".into());
    assert_eq!(
        daily.view_window_at(now, offset).as_deref(),
        Some("daily:09:30")
    );

    let interval = ReminderEntry::new_interval(
        "i1".into(),
        "喝水".into(),
        30 * 60_000,
        Some("09:00".into()),
        Some("18:00".into()),
    );
    assert_eq!(
        interval.view_window_at(now, offset).as_deref(),
        Some("09:00-18:00")
    );
}
