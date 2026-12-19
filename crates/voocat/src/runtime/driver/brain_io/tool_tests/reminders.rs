//! 大模型定时提醒工具（set_reminder / list_reminders / cancel_reminder）参数校验与落盘单测。

use whisker_core::{geom::Point, time::MonoMs};

use super::invoke_tool;
use crate::runtime::tests as rt_tests;

mod list_cancel;

#[test]
fn set_reminder_supports_in_minutes_daily_at_and_rejects_invalid_args() {
    use crate::reminders::load as load_reminders;
    use crate::runtime::brain::{Brain, Memory};
    use whisker_core::mind::ReminderSchedule;

    let dir = std::env::temp_dir().join(format!("voocat-set-reminder-r16-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (mut app, _rx) = rt_tests::app(rt_tests::monitors(), Point::new(0, 0), None);
    app.reminders_path = dir.join("reminders.json");
    app.brain = Some(Brain::fake(Memory::default(), |_| unreachable!()));
    let now = app.clock.mono();
    let call = |app: &mut crate::runtime::App, args: &str| invoke_tool(app, "set_reminder", args);

    // 1. 一次性 in_minutes -> Once；2. 每日固定点 daily_at -> Daily。
    let unix_before = app.clock.unix().0;
    call(&mut app, r#"{"text":"喝水","in_minutes":1}"#);
    assert_eq!(app.world.speech(now), Some("好呀，记下啦，到点我叫你～"));
    call(&mut app, r#"{"text":"站会","daily_at":"9:30"}"#);
    assert_eq!(app.world.speech(now), Some("好呀，记下啦，到点我叫你～"));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    let saved = loop {
        app.poll_worker();
        let list = load_reminders(&app.reminders_path).unwrap();
        if list.len() == 2 {
            break list;
        }
        assert!(std::time::Instant::now() < deadline, "后台写提醒超时");
        std::thread::sleep(std::time::Duration::from_millis(5));
    };
    match saved[0].schedule() {
        ReminderSchedule::Once { at_unix_ms, done } => {
            assert!(
                !done && at_unix_ms >= unix_before + 60_000 && at_unix_ms <= unix_before + 65_000
            );
        }
        other => panic!("expected Once, got {other:?}"),
    }
    assert_eq!(
        saved[1].schedule(),
        ReminderSchedule::Daily {
            at_secs: 9 * 3600 + 30 * 60
        }
    );

    // 3. 冲突/非法参数全部拒绝并如实反馈，不写入新条目。
    for args in [
        r#"{"text":"缺时间"}"#,
        r#"{"text":"冲突","in_minutes":5,"every_minutes":10}"#,
        r#"{"text":"冲突2","in_minutes":5,"daily_at":"09:00"}"#,
        r#"{"text":"范围","in_minutes":0}"#,
        r#"{"text":"范围2","in_minutes":1441}"#,
        r#"{"text":"带窗口","in_minutes":5,"from":"9:00"}"#,
        r#"{"text":"格式错","daily_at":"25:99"}"#,
        r#"{"text":"每日带窗口","daily_at":"09:00","to":"18:00"}"#,
    ] {
        call(&mut app, args);
        let line = app.world.speech(now).unwrap();
        assert!(line.starts_with("喵，提醒没设上："), "{args} -> {line}");
    }
    assert_eq!(load_reminders(&app.reminders_path).unwrap().len(), 2);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn parse_at_spec_handles_absolute_local_and_hhmm_rollover() {
    use super::super::tools::parse_at_spec;
    let offset = 8 * 3600;
    let day = whisker_core::time::days_from_civil(2026, 12, 18) as u64;
    // 2026-12-18 10:00:00 +08:00。
    let now_ms = (day * 86_400 + 2 * 3600) * 1_000;
    let (ts_abs, lbl_abs) = parse_at_spec("2026-12-20 14:30", now_ms, offset).unwrap();
    assert_eq!(ts_abs, ((day + 2) * 86_400 + 6 * 3600 + 30 * 60) * 1_000);
    assert_eq!(lbl_abs, "2026-12-20 14:30");

    let (ts_iso, _) = parse_at_spec("2026-12-20T09:05", now_ms, offset).unwrap();
    assert_eq!(ts_iso, ((day + 2) * 86_400 + 3600 + 5 * 60) * 1_000);

    // 同日尚未到达：落今天。
    let (ts_later, lbl_later) = parse_at_spec("14:30", now_ms, offset).unwrap();
    assert_eq!(ts_later, (day * 86_400 + 6 * 3600 + 30 * 60) * 1_000);
    assert_eq!(lbl_later, "14:30");

    // 等于或早于此刻：顺延明日。
    let (ts_eq, _) = parse_at_spec("10:00", now_ms, offset).unwrap();
    assert_eq!(ts_eq, ((day + 1) * 86_400 + 2 * 3600) * 1_000);
    let (ts_past, _) = parse_at_spec("08:30", now_ms, offset).unwrap();
    assert_eq!(ts_past, ((day + 1) * 86_400 + 30 * 60) * 1_000);

    for bad in ["", "15m", "+10m", "2026-12-20", "2026-02-30 10:00", "25:00"] {
        assert!(parse_at_spec(bad, now_ms, offset).is_err(), "{bad}");
    }
}

#[test]
fn set_reminder_supports_at_and_weekdays_and_rejects_conflicts() {
    use crate::reminders::load as load_reminders;
    use crate::runtime::brain::{Brain, Memory};
    use whisker_core::mind::ReminderSchedule;

    let dir = std::env::temp_dir().join(format!("voocat-set-rem-r48-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (mut app, _rx) = rt_tests::app(rt_tests::monitors(), Point::new(0, 0), None);
    app.reminders_path = dir.join("reminders.json");
    app.brain = Some(Brain::fake(Memory::default(), |_| unreachable!()));
    let now = app.clock.mono();
    app.clock_override = Some((8 * 3600, MonoMs(now.0 + 60_000)));
    let call = |app: &mut crate::runtime::App, args: &str| invoke_tool(app, "set_reminder", args);

    call(&mut app, r#"{"text":"发版","at":"2026-12-20 14:30"}"#);
    assert_eq!(app.world.speech(now), Some("好呀，记下啦，到点我叫你～"));
    call(
        &mut app,
        r#"{"text":"站会","daily_at":"9:30","weekdays":"mon-fri"}"#,
    );
    assert_eq!(app.world.speech(now), Some("好呀，记下啦，到点我叫你～"));
    call(
        &mut app,
        r#"{"text":"喝牛奶","daily_at":"21:00","weekdays":"daily"}"#,
    );
    assert_eq!(app.world.speech(now), Some("好呀，记下啦，到点我叫你～"));

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    let saved = loop {
        app.poll_worker();
        let list = load_reminders(&app.reminders_path).unwrap();
        if list.len() == 3 {
            break list;
        }
        assert!(std::time::Instant::now() < deadline, "后台写提醒超时");
        std::thread::sleep(std::time::Duration::from_millis(5));
    };
    let day = whisker_core::time::days_from_civil(2026, 12, 20) as u64;
    assert_eq!(
        saved[0].schedule(),
        ReminderSchedule::Once {
            at_unix_ms: (day * 86_400 + 6 * 3600 + 30 * 60) * 1_000,
            done: false,
        }
    );
    assert_eq!(saved[1].weekdays.as_deref(), Some(&[1, 2, 3, 4, 5][..]));
    assert_eq!(saved[2].weekdays, None);

    for bad in [
        r#"{"text":"冲突","at":"2026-12-20 14:30","in_minutes":5}"#,
        r#"{"text":"冲突","at":"14:30","daily_at":"09:00"}"#,
        r#"{"text":"冲突","at":"14:30","every_minutes":30}"#,
        r#"{"text":"带窗","at":"14:30","from":"09:00","to":"18:00"}"#,
        r#"{"text":"错型","at":12345}"#,
        r#"{"text":"错值","at":"15m"}"#,
        r#"{"text":"周冲突","in_minutes":10,"weekdays":"1-5"}"#,
        r#"{"text":"周冲突","at":"14:30","weekdays":"weekdays"}"#,
        r#"{"text":"周冲突","every_minutes":30,"weekdays":"mon"}"#,
        r#"{"text":"周非法","daily_at":"09:00","weekdays":"funday"}"#,
        r#"{"text":"周错型","daily_at":"09:00","weekdays":[1,3]}"#,
    ] {
        call(&mut app, bad);
        let line = app.world.speech(now).unwrap();
        assert!(line.starts_with("喵，提醒没设上："), "{bad} -> {line}");
    }
    assert_eq!(load_reminders(&app.reminders_path).unwrap().len(), 3);
    let _ = std::fs::remove_dir_all(&dir);
}
