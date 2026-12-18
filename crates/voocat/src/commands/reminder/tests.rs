//! reminder 子命令单元测试：通知结果文案、参数校验与三模式增删查回环。

use super::*;

const ALL_OPTS: &[&str] = &[
    "text", "every", "from", "to", "daily", "weekdays", "in", "once", "instance",
];

#[test]
fn notify_result_is_spelled_out() {
    let (value, hint) = note_notify(json!({"ok": true}), &Notified::NotRunning);
    assert_eq!(value["notified"], "not_running");
    assert!(value.get("notify_error").is_none() && hint.contains("没在跑"));
    let (value, hint) = note_notify(json!({"ok": true}), &Notified::Failed("超时".into()));
    assert_eq!(value["notified"], "failed");
    assert_eq!(value["notify_error"], "超时");
    assert!(hint.contains("超时") && hint.contains("重启实例"));
    let (_, hint) = note_notify(json!({}), &Notified::Reloaded);
    assert!(hint.contains("已重读"));
}

#[test]
fn add_rejects_empty_overlong_and_invalid_time_formats() {
    let call = |args: &[&str]| add(&Opts::parse(args, ALL_OPTS, &[]).unwrap(), false);
    assert_eq!(
        call(&["--text", "", "--every", "45m"]).unwrap_err().kind(),
        io::ErrorKind::InvalidInput
    );
    assert!(
        call(&["--text", " \n\u{1} ", "--every", "45m"])
            .unwrap_err()
            .to_string()
            .contains("空的")
    );
    let long = "长".repeat(reminders::MAX_TEXT_CHARS + 1);
    assert!(
        call(&["--text", &long, "--every", "45m"])
            .unwrap_err()
            .to_string()
            .contains("太长")
    );
    for bad in [
        vec!["--daily", "25:00"],
        vec!["--daily", "9:99"],
        vec!["--in", "0m"],
        vec!["--once", "2026-02-30 12:00"],
        vec!["--once", "not-a-time"],
        vec!["--every", "30m", "--daily", "09:00"],
        vec!["--daily", "09:00", "--from", "08:00", "--to", "18:00"],
        vec!["--every", "30m", "--weekdays", "1-5"],
        vec!["--in", "15m", "--weekdays", "weekdays"],
        vec!["--once", "2026-12-20 14:30", "--weekdays", "mon,wed"],
        vec!["--daily", "09:00", "--weekdays", "invalid"],
    ] {
        let opts = Opts::parse(&bad, ALL_OPTS, &[]).unwrap();
        let err = parse_schedule_from_opts(&opts, 1_700_000_000_000, 0).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidInput, "{bad:?} -> {err}");
    }
}

#[test]
fn three_modes_add_and_list_json_and_human_round_trip() {
    let dir = std::env::temp_dir().join(format!("voocat-reminder-3mode-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let path = dir.join("reminders.json");
    let offset = 8 * 3600;
    // 2026-12-18 10:00:00 +08:00。
    let day = whisker_core::time::days_from_civil(2026, 12, 18) as u64;
    let base_now = (day * 86_400 + 2 * 3600) * 1_000;
    let parse = |args: &[&str]| {
        parse_schedule_from_opts(&Opts::parse(args, ALL_OPTS, &[]).unwrap(), base_now, offset)
            .unwrap()
    };

    let e1 = add_with_schedule(
        &path,
        "看看远处",
        parse(&["--every", "45m", "--from", "9:00", "--to", "18:00"]),
    )
    .unwrap();
    let e2 = add_with_schedule(
        &path,
        "早安拉伸",
        parse(&["--daily", "9:30", "--weekdays", "mon-fri"]),
    )
    .unwrap();
    let e3 = add_with_schedule(&path, "取快递", parse(&["--in", "15m"])).unwrap();
    let e4 = add_with_schedule(&path, "周会", parse(&["--once", "2026-12-20 14:30"])).unwrap();
    // 2026-12-20 14:30 +08:00 对应 UTC 06:30。
    let expected_e4_ms = ((day + 2) * 86_400 + 6 * 3600 + 30 * 60) * 1_000;
    assert_eq!(e4.every_ms, expected_e4_ms);
    reminders::update(&path, |entries| {
        entries.push(ReminderEntry::new_once(
            "r99999".into(),
            "已过会议".into(),
            base_now,
            "10:00".into(),
            true,
        ));
        Ok(())
    })
    .unwrap();
    assert_eq!(set_entry_enabled(&path, &e2.id, false).unwrap(), Some(true));
    assert_eq!(
        set_entry_enabled(&path, &e2.id, false).unwrap(),
        Some(false)
    );

    let loaded = reminders::load(&path).unwrap();
    assert_eq!(loaded.len(), 5);
    assert_eq!(
        [&loaded[0].id, &loaded[1].id, &loaded[2].id, &loaded[3].id],
        [&e1.id, &e2.id, &e3.id, &e4.id]
    );

    let list_json = format_list_json_at(&loaded, base_now, offset);
    let arr = list_json["reminders"].as_array().unwrap();
    assert_eq!(arr[0]["mode"], "interval");
    assert_eq!(arr[0]["every_ms"], 45 * 60_000);
    assert_eq!(arr[0]["every_minutes"], 45);
    assert_eq!(arr[0]["from"], "9:00");
    assert_eq!(arr[0]["enabled"], true);
    assert_eq!(arr[1]["mode"], "daily");
    assert_eq!(arr[1]["at"], "09:30");
    assert_eq!(arr[1]["enabled"], false);
    assert_eq!(arr[1]["weekdays"], json!([1, 2, 3, 4, 5]));
    assert_eq!(arr[1]["when"], "工作日 09:30");
    assert_eq!(arr[2]["mode"], "once");
    assert_eq!(arr[2]["at_unix_ms"], base_now + 15 * 60_000);
    assert_eq!(arr[2]["when"], "今天 10:15");
    assert_eq!(arr[2]["fired"], false);
    assert_eq!(arr[3]["label"], "2026-12-20 14:30");
    assert_eq!(arr[3]["when"], "12-20 14:30");
    assert_eq!(arr[4]["fired"], true);

    let human = format_list_human_at(&loaded, base_now, offset);
    assert!(
        human.contains("每 45 分钟") && human.contains("限 9:00 到 18:00"),
        "{human}"
    );
    assert!(
        human.contains("工作日 09:30") && human.contains("早安拉伸（已停用）"),
        "{human}"
    );
    assert!(human.contains("单次 今天 10:15（待触发）"), "{human}");
    assert!(human.contains("单次 12-20 14:30（待触发）"), "{human}");
    assert!(human.contains("单次 今天 10:00（已触发）"), "{human}");

    assert!(remove_entry(&path, &e1.id).unwrap());
    assert!(!remove_entry(&path, &e1.id).unwrap());
    assert_eq!(reminders::load(&path).unwrap().len(), 4);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn enable_disable_and_prune_respect_retention_and_all_done() {
    let dir = std::env::temp_dir().join(format!("voocat-reminder-ops-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let path = dir.join("reminders.json");
    let now = 20 * 86_400_000u64;
    reminders::update(&path, |entries| {
        let mut old =
            ReminderEntry::new_once("r1".into(), "过期".into(), 1000, "10:00".into(), true);
        old.done_at_ms = Some(now - reminders::DONE_ONCE_RETENTION_MS);
        let mut recent =
            ReminderEntry::new_once("r2".into(), "近期".into(), 1000, "10:00".into(), true);
        recent.done_at_ms = Some(now - 86_400_000);
        let open = ReminderEntry::new_once("r3".into(), "待办".into(), 1000, "10:00".into(), false);
        entries.extend([old, recent, open]);
        Ok(())
    })
    .unwrap();

    assert_eq!(set_entry_enabled(&path, "r999", false).unwrap(), None);
    assert_eq!(set_entry_enabled(&path, "r3", false).unwrap(), Some(true));
    assert!(
        !reminders::load(&path)
            .unwrap()
            .iter()
            .find(|e| e.id == "r3")
            .unwrap()
            .enabled
    );
    assert_eq!(set_entry_enabled(&path, "r3", true).unwrap(), Some(true));
    assert!(
        reminders::load(&path)
            .unwrap()
            .iter()
            .find(|e| e.id == "r3")
            .unwrap()
            .enabled
    );

    // 默认仅清理满 7 天的 once:done。
    assert_eq!(prune_entries(&path, false, now).unwrap(), 1);
    let ids: Vec<_> = reminders::load(&path)
        .unwrap()
        .into_iter()
        .map(|e| e.id)
        .collect();
    assert_eq!(ids, vec!["r2", "r3"]);

    // --all-done 清理全部 once:done，保留未完成条目。
    assert_eq!(prune_entries(&path, true, now).unwrap(), 1);
    let ids: Vec<_> = reminders::load(&path)
        .unwrap()
        .into_iter()
        .map(|e| e.id)
        .collect();
    assert_eq!(ids, vec!["r3"]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn noop_toggle_and_prune_skip_notify_and_keep_json_fields() {
    let mut called = 0usize;
    let (v, msg) = build_toggle_response("r1", true, false, || {
        called += 1;
        Notified::Reloaded
    });
    assert_eq!(called, 0, "changed == false 时不应通知实例");
    assert_eq!(
        v,
        json!({"ok": true, "id": "r1", "enabled": true, "changed": false, "notified": "skipped"})
    );
    assert_eq!(msg, "提醒 r1 原本已是启用状态");

    let (v_off, msg_off) = build_toggle_response("r1", false, false, || {
        called += 1;
        Notified::Reloaded
    });
    assert_eq!(called, 0);
    assert_eq!(v_off["enabled"], false);
    assert_eq!(msg_off, "提醒 r1 原本已是停用状态");

    let (v_chg, msg_chg) = build_toggle_response("r1", false, true, || {
        called += 1;
        Notified::Reloaded
    });
    assert_eq!(called, 1);
    assert_eq!(v_chg["notified"], "reloaded");
    assert!(msg_chg.contains("已停用提醒 r1") && msg_chg.contains("已重读"));

    let (vp, mp) = build_prune_response(0, true, || {
        called += 1;
        Notified::Reloaded
    });
    assert_eq!(called, 1, "removed == 0 时不应通知实例");
    assert_eq!(
        vp,
        json!({"ok": true, "removed": 0, "all_done": true, "notified": "skipped"})
    );
    assert_eq!(mp, "没有需要清理的已完成单次提醒");

    let (vp2, mp2) = build_prune_response(2, false, || {
        called += 1;
        Notified::NotRunning
    });
    assert_eq!(called, 2);
    assert_eq!(vp2["removed"], 2);
    assert_eq!(vp2["notified"], "not_running");
    assert!(mp2.contains("已清理 2 条"));
}
