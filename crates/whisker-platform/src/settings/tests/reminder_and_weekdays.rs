//! 设置面板提醒模式与星期输入解析格式化单元测试。

use super::super::*;

#[test]
fn reminder_kind_parse_and_format_all_modes() {
    let interval = NewReminder {
        text: "喝口水".into(),
        every_minutes: 30,
        from: None,
        to: None,
        weekdays: None,
    };
    assert_eq!(
        format_reminder_row(&interval.text, &parse_new_reminder_kind(&interval)),
        "[每30分] 喝口水"
    );
    let interval_win = NewReminder {
        text: "站起来".into(),
        every_minutes: 1,
        from: Some("09:00".into()),
        to: Some("18:00".into()),
        weekdays: None,
    };
    assert_eq!(
        format_reminder_row(&interval_win.text, &parse_new_reminder_kind(&interval_win)),
        "[每1分 09:00-18:00] 站起来"
    );
    let daily = new_daily_reminder("晨会".into(), "09:30".into());
    assert_eq!(daily.weekdays, None);
    assert_eq!(
        format_reminder_row(&daily.text, &parse_new_reminder_kind(&daily)),
        "[每天 09:30] 晨会"
    );
    let weekly =
        new_daily_reminder("周会".into(), "10:00".into()).with_weekdays(Some(vec![5, 1, 3, 1]));
    assert_eq!(weekly.weekdays, Some(vec![1, 3, 5]));
    assert_eq!(
        format_reminder_new_row(&weekly),
        "[周一、三、五 10:00] 周会"
    );
    let once = new_once_reminder("开会".into(), "14:00".into(), 1_700_000_000_000);
    assert_eq!(
        parse_new_reminder_kind(&once),
        ReminderKind::Once {
            label: "14:00".into(),
            at_unix_ms: 1_700_000_000_000,
            done: false,
        }
    );
    assert_eq!(
        format_reminder_row(&once.text, &parse_new_reminder_kind(&once)),
        "[单次 14:00] 开会"
    );
    assert_eq!(
        format_reminder_view_row(&ReminderView {
            id: "1".into(),
            text: "晨会".into(),
            every_minutes: 1440,
            window: Some("daily:09:30".into()),
            enabled: true,
            weekdays: None,
            done: false,
        }),
        "[每天 09:30] 晨会"
    );
    assert_eq!(
        format_reminder_view_row(&ReminderView {
            id: "2".into(),
            text: "开会".into(),
            every_minutes: 1,
            window: Some("once-done:14:00".into()),
            enabled: true,
            weekdays: None,
            done: true,
        }),
        "[单次 14:00 已完成] 开会"
    );
    assert_eq!(
        format_reminder_view_row(&ReminderView {
            id: "3".into(),
            text: "打卡".into(),
            every_minutes: 1440,
            window: Some("daily:09:00".into()),
            enabled: false,
            weekdays: Some(vec![1, 2, 3, 4, 5]),
            done: false,
        }),
        "[工作日 09:00] 打卡（已停用）"
    );
    assert_eq!(
        format_reminder_view_row(&ReminderView {
            id: "4".into(),
            text: "取快递".into(),
            every_minutes: 1,
            window: Some("once:今天 18:30".into()),
            enabled: true,
            weekdays: None,
            done: true,
        }),
        "[单次 今天 18:30 已完成] 取快递"
    );
}

#[test]
fn weekdays_parse_and_format_helpers_cover_aliases_and_errors() {
    assert_eq!(parse_weekdays_input("工作日").unwrap(), vec![1, 2, 3, 4, 5]);
    assert_eq!(
        parse_weekdays_input("weekdays").unwrap(),
        vec![1, 2, 3, 4, 5]
    );
    assert_eq!(parse_weekdays_input("weekend").unwrap(), vec![6, 7]);
    assert_eq!(parse_weekdays_input("每天").unwrap(), Vec::<u8>::new());
    assert_eq!(
        parse_weekdays_input("mon-fri").unwrap(),
        vec![1, 2, 3, 4, 5]
    );
    assert_eq!(parse_weekdays_input("5，1,3").unwrap(), vec![1, 3, 5]);
    assert_eq!(parse_weekdays_input("周一,周日").unwrap(), vec![1, 7]);
    for bad in ["", "  ", "0", "8", "5-1", "1,,3", "1-3-5", "funday"] {
        assert!(parse_weekdays_input(bad).is_err(), "应拒绝：{bad}");
    }
    assert_eq!(format_weekdays_label(&[]), "每天");
    assert_eq!(format_weekdays_label(&[1, 2, 3, 4, 5, 6, 7]), "每天");
    assert_eq!(format_weekdays_label(&[1, 2, 3, 4, 5]), "工作日");
    assert_eq!(format_weekdays_label(&[6, 7]), "周末");
    assert_eq!(format_weekdays_label(&[5, 1, 3]), "周一、三、五");
}
