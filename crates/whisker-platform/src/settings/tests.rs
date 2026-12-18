//! 设置面板数据契约、提醒模式格式化与会话扩展单元测试。

use super::*;

static SESSION_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[test]
fn settings_extras_session_roundtrip() {
    let _guard = SESSION_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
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

#[test]
fn mod_row_token_usage_and_session_callbacks_roundtrip() {
    let _guard = SESSION_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    begin_session("团子".into());
    assert!(mod_handler().is_none());
    assert!(token_usage_loader().is_none());
    assert!(initial_mods().is_empty());

    let entry = ModEntryView {
        id: "default-lines".into(),
        name: "默认台词".into(),
        version: "0.1.0".into(),
        bundled: true,
        enabled: true,
        error: None,
    };
    assert_eq!(
        format_mod_row(&entry),
        "默认台词 (default-lines) v0.1.0 [内置 · 已启用]"
    );
    set_initial_mods(vec![entry]);
    assert_eq!(initial_mods().len(), 1);

    set_mod_handler(Some(std::sync::Arc::new(|_| {
        Ok(ModActionOutcome {
            mods: Vec::new(),
            message: "ok".into(),
            conflict: false,
        })
    })));
    assert!(mod_handler().is_some());
    mark_mods_reload_requested();

    let view = TokenUsageView {
        day_label: "2026-12-18".into(),
        today: TokenUsageCounts {
            requests: 2,
            input_tokens: 100,
            output_tokens: 40,
            cache_read_tokens: 30,
            cache_write_tokens: 10,
        },
        total: TokenUsageCounts {
            requests: 5,
            input_tokens: 500,
            output_tokens: 120,
            cache_read_tokens: 80,
            cache_write_tokens: 20,
        },
        by_provider: vec![TokenUsageBucketView {
            key: "deepseek".into(),
            counts: TokenUsageCounts {
                requests: 5,
                input_tokens: 500,
                output_tokens: 120,
                cache_read_tokens: 80,
                cache_write_tokens: 20,
            },
        }],
        by_model: Vec::new(),
    };
    assert_eq!(view.today.io_total(), 140);
    let text = format_token_usage_text(&view);
    assert!(text.contains("in+out 140"), "{text}");
    assert!(text.contains("in 100  out 40"), "{text}");
    assert!(text.contains("cache_read 30  cache_write 10"), "{text}");
    assert!(
        text.contains("deepseek · 5次 | in 500 / out 120 / cr 80 / cw 20"),
        "{text}"
    );
    assert!(text.contains("按模型：暂无记录"), "{text}");

    let v_clone = view.clone();
    set_token_usage_loader(Some(std::sync::Arc::new(move || v_clone.clone())));
    assert_eq!(token_usage_loader().unwrap()(), view);

    let extras = take_session();
    assert!(extras.mods_reload_requested);
    assert_eq!(current_session_token(), 0);
    assert!(mod_handler().is_none());
    assert!(token_usage_loader().is_none());
    assert!(initial_mods().is_empty());
}

#[test]
fn session_token_ignores_stale_mod_reload_after_close_and_reopen() {
    let _guard = SESSION_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _ = take_session();
    assert_eq!(current_session_token(), 0);
    assert!(!mark_mods_reload_requested_for(0));
    mark_mods_reload_requested();
    assert!(!take_session().mods_reload_requested);

    begin_session("一号".into());
    let t1 = current_session_token();
    assert_ne!(t1, 0);
    assert!(!mark_mods_reload_requested_for(t1.wrapping_add(99)));
    assert!(mark_mods_reload_requested_for(t1));
    assert!(take_session().mods_reload_requested);
    assert_eq!(current_session_token(), 0);

    // 关闭后旧令牌不得再次置位。
    assert!(!mark_mods_reload_requested_for(t1));
    assert!(!take_session().mods_reload_requested);

    // 开启新会话后，旧令牌仍应被忽略，不得污染新会话。
    begin_session("二号".into());
    let t2 = current_session_token();
    assert!(t2 != 0 && t2 != t1);
    assert!(!mark_mods_reload_requested_for(t1));
    let extras2 = take_session();
    assert_eq!(extras2.cat_name, "二号");
    assert!(!extras2.mods_reload_requested);
}
