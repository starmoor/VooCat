//! 设置面板数据契约、提醒模式格式化与会话扩展单元测试。

use super::*;

#[test]
fn settings_extras_session_roundtrip() {
    begin_session("小胖".into());
    assert!(model_fetcher().is_none());
    let fetcher: ModelListFetcher = std::sync::Arc::new(|req| {
        assert!(!format!("{req:?}").contains("sk-secret"));
        Ok(vec![format!("{}-m1", req.provider)])
    });
    set_model_fetcher(Some(fetcher));
    let got = model_fetcher().expect("应读到已注入回调")(ModelListRequest {
        provider: "deepseek".into(),
        base_url: String::new(),
        api_key: "sk-secret".into(),
    })
    .unwrap();
    assert_eq!(got, vec!["deepseek-m1".to_string()]);
    set_instance_names(vec![("cat-1".into(), "小胖".into())]);
    assert_eq!(current_cat_name(), "小胖");
    assert_eq!(instance_cat_name("cat-1").as_deref(), Some("小胖"));
    set_instance_cat_name("cat-1".into(), "团子".into());
    set_instance_cat_name("cat-2".into(), "橘子".into());
    set_new_cat_name(Some("团子".into()));
    push_delete_instance("cat-2".into());
    push_delete_instance("cat-2".into());
    let taken = take_session();
    assert_eq!(taken.cat_name, "小胖");
    assert_eq!(taken.new_cat_name.as_deref(), Some("团子"));
    assert_eq!(taken.delete_instance_ids, vec!["cat-2".to_string()]);
    assert_eq!(
        taken.renamed_instances,
        vec![
            ("cat-1".to_string(), "团子".to_string()),
            ("cat-2".to_string(), "橘子".to_string()),
        ]
    );
    assert_eq!(take_session(), SettingsExtras::default());
    assert!(model_fetcher().is_none());
}

#[test]
fn format_instance_row_covers_named_fallback_and_states() {
    assert_eq!(
        format_instance_row("cat-1", Some("团子"), true, true),
        "团子 (cat-1) [当前]"
    );
    assert_eq!(
        format_instance_row("cat-2", Some("橘子"), true, false),
        "橘子 (cat-2) [运行中]"
    );
    assert_eq!(
        format_instance_row("cat-3", Some("  "), false, false),
        "cat-3 [未运行]"
    );
    assert_eq!(
        format_instance_row("cat-4", None, false, false),
        "cat-4 [未运行]"
    );
}

#[test]
fn reminder_kind_parse_and_format_all_modes() {
    let interval = NewReminder {
        text: "喝口水".into(),
        every_minutes: 30,
        from: None,
        to: None,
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
    };
    assert_eq!(
        format_reminder_row(&interval_win.text, &parse_new_reminder_kind(&interval_win)),
        "[每1分 09:00-18:00] 站起来"
    );
    let daily = new_daily_reminder("晨会".into(), "09:30".into());
    assert_eq!(
        format_reminder_row(&daily.text, &parse_new_reminder_kind(&daily)),
        "[每天 09:30] 晨会"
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
        }),
        "[每天 09:30] 晨会"
    );
    assert_eq!(
        format_reminder_view_row(&ReminderView {
            id: "2".into(),
            text: "开会".into(),
            every_minutes: 1,
            window: Some("once-done:14:00".into()),
        }),
        "[单次 14:00 已完成] 开会"
    );
}
