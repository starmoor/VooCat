//! reminder 子命令单元测试：通知结果文案、参数校验与三模式增删查回环。

use super::*;

const ALL_OPTS: &[&str] = &[
    "text", "every", "from", "to", "daily", "in", "once", "instance",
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
    ] {
        let opts = Opts::parse(&bad, ALL_OPTS, &[]).unwrap();
        let err = parse_schedule_from_opts(&opts, 1_700_000_000_000).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidInput, "{bad:?} -> {err}");
    }
}

#[test]
fn three_modes_add_and_list_json_and_human_round_trip() {
    let dir = std::env::temp_dir().join(format!("voocat-reminder-3mode-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let path = dir.join("reminders.json");
    let base_now = 1_700_000_000_000u64;
    let parse = |args: &[&str]| {
        parse_schedule_from_opts(&Opts::parse(args, ALL_OPTS, &[]).unwrap(), base_now).unwrap()
    };

    let e1 = add_with_schedule(
        &path,
        "看看远处",
        parse(&["--every", "45m", "--from", "9:00", "--to", "18:00"]),
    )
    .unwrap();
    let e2 = add_with_schedule(&path, "早安拉伸", parse(&["--daily", "9:30"])).unwrap();
    let e3 = add_with_schedule(&path, "取快递", parse(&["--in", "15m"])).unwrap();
    let e4 = add_with_schedule(&path, "周会", parse(&["--once", "2026-12-20 14:30"])).unwrap();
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

    let loaded = reminders::load(&path).unwrap();
    assert_eq!(loaded.len(), 5);
    assert_eq!(
        [&loaded[0].id, &loaded[1].id, &loaded[2].id, &loaded[3].id],
        [&e1.id, &e2.id, &e3.id, &e4.id]
    );

    let list_json = format_list_json(&loaded);
    let arr = list_json["reminders"].as_array().unwrap();
    assert_eq!(arr[0]["mode"], "interval");
    assert_eq!(arr[0]["every_ms"], 45 * 60_000);
    assert_eq!(arr[0]["every_minutes"], 45);
    assert_eq!(arr[0]["from"], "9:00");
    assert_eq!(arr[1]["mode"], "daily");
    assert_eq!(arr[1]["at"], "09:30");
    assert_eq!(arr[2]["mode"], "once");
    assert_eq!(arr[2]["at_unix_ms"], base_now + 15 * 60_000);
    assert_eq!(arr[2]["fired"], false);
    assert_eq!(arr[3]["label"], "2026-12-20 14:30");
    assert_eq!(arr[4]["fired"], true);

    let human = format_list_human(&loaded);
    assert!(
        human.contains("每 45 分钟") && human.contains("限 9:00 到 18:00"),
        "{human}"
    );
    assert!(
        human.contains("每天 09:30") && human.contains("早安拉伸"),
        "{human}"
    );
    assert!(human.contains("单次 15分钟后（待触发）"), "{human}");
    assert!(human.contains("单次 2026-12-20 14:30（待触发）"), "{human}");
    assert!(human.contains("单次 10:00（已触发）"), "{human}");

    assert!(remove_entry(&path, &e1.id).unwrap());
    assert!(!remove_entry(&path, &e1.id).unwrap());
    assert_eq!(reminders::load(&path).unwrap().len(), 4);
    let _ = std::fs::remove_dir_all(&dir);
}
