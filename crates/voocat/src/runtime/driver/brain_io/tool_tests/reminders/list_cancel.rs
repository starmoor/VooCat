//! 定时提醒列表查询、过滤、截断上限与异步取消工具单测。

use whisker_core::geom::Point;

use super::super::invoke_tool;
use crate::runtime::tests as rt_tests;

#[test]
fn list_and_cancel_reminders_cover_filtering_cap_and_reload() {
    use crate::reminders::{self, ReminderEntry};
    use crate::runtime::brain::{Ask, Brain, Memory};
    use serde_json::json;
    use whisker_core::logging::{LogLevel, Logger};
    use whisker_llm::ChatOutcome;

    let dir = std::env::temp_dir().join(format!("voocat-list-cancel-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let log_path = dir.join("voocat.log");
    let (mut app, _rx) = rt_tests::app(rt_tests::monitors(), Point::new(0, 0), None);
    app.reminders_path = dir.join("reminders.json");
    app.logger = Logger::to_file(LogLevel::Info, &log_path).unwrap();
    let (prompt_tx, prompt_rx) = std::sync::mpsc::channel::<String>();
    app.brain = Some(Brain::fake(Memory::default(), move |job| {
        let _ = prompt_tx.send(job.messages[0].content.clone());
        Ok(ChatOutcome::default())
    }));
    let now = app.clock.mono();
    let now_ms = app.clock.unix().0;

    // 1. 空表查询与 tool_only 回复。
    assert_eq!(
        app.run_tool("list_reminders", Some(json!({}))),
        "当前没有任何提醒"
    );
    invoke_tool(&mut app, "list_reminders", "{}");
    let empty_line = app.world.speech(now).unwrap();
    assert!(empty_line.contains("没有任何提醒") && !empty_line.contains("走神"));

    // 2. 过滤 once:done、include_done=true 及停用/重复日标记。
    reminders::update(&app.reminders_path, |entries| {
        entries.push(ReminderEntry::new_once(
            "r-done".into(),
            "旧事".into(),
            now_ms,
            "09:00".into(),
            true,
        ));
        Ok(())
    })
    .unwrap();
    assert!(
        app.run_tool("list_reminders", Some(json!({})))
            .contains("另有 1 条已完成")
    );

    reminders::update(&app.reminders_path, |entries| {
        entries.push(
            ReminderEntry::new_daily("r1".into(), "站会".into(), "09:30".into())
                .with_weekdays(Some(vec![1, 2, 3, 4, 5])),
        );
        let mut off = ReminderEntry::new_once(
            "r3".into(),
            "拿药".into(),
            now_ms + 300_000,
            "10:00".into(),
            false,
        );
        off.enabled = false;
        entries.push(off);
        Ok(())
    })
    .unwrap();
    app.reload_reminders().unwrap();
    let active = app.run_tool("list_reminders", Some(json!({})));
    assert!(
        active.contains("[r1] 工作日 09:30 站会") && active.contains("（已停用）"),
        "{active}"
    );
    assert!(!active.contains("r-done"), "{active}");
    let all = app.run_tool("list_reminders", Some(json!({"include_done": true})));
    assert!(
        all.contains("r-done") && all.contains("（已完成）"),
        "{all}"
    );

    // 3. cancel_reminder 非法 ID 同步拦截。
    for bad in [
        "{}",
        r#"{"id":""}"#,
        r#"{"id":"r"}"#,
        r#"{"id":"123"}"#,
        r#"{"id":"r 1"}"#,
    ] {
        invoke_tool(&mut app, "cancel_reminder", bad);
        let line = app.world.speech(now).unwrap();
        assert!(
            line.starts_with("喵，提醒没取消掉：") && !line.contains("走神"),
            "{bad} -> {line}"
        );
    }

    // 4. 不存在的 ID 与合法 ID 异步删除并刷新 Brain 摘要。
    assert!(
        app.run_tool("cancel_reminder", Some(json!({"id": "r999"})))
            .contains("后台取消")
    );
    invoke_tool(&mut app, "cancel_reminder", r#"{"id":"r1"}"#);
    assert_eq!(app.world.speech(now), Some("好呀，帮主人取消掉啦～"));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    let mut log_text = String::new();
    while !log_text.contains("已取消提醒 r1") {
        app.poll_worker();
        log_text = std::fs::read_to_string(&log_path).unwrap_or_default();
        assert!(
            std::time::Instant::now() < deadline,
            "等待 cancel_reminder 超时：{log_text}"
        );
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(log_text.contains("未找到编号为 r999 的提醒"), "{log_text}");
    let remain = reminders::load(&app.reminders_path).unwrap();
    assert_eq!(remain.len(), 2);
    assert!(!remain.iter().any(|e| e.id == "r1"));
    let local = app.local_now();
    assert!(
        app.brain
            .as_mut()
            .unwrap()
            .ask(&app.world, local, Ask::Chat { text: "查".into() })
    );
    let sys = prompt_rx
        .recv_timeout(std::time::Duration::from_secs(5))
        .unwrap();
    assert!(!sys.contains("[r1]"), "删除后 Brain 摘要应清除 r1：{sys}");

    // 5. 超 30 条截断并注明总数；无后台线程时 cancel 返回明确提示。
    reminders::update(&app.reminders_path, |entries| {
        for i in 10..45 {
            entries.push(ReminderEntry::new_interval(
                format!("r{i}"),
                format!("项{i}"),
                600_000,
                None,
                None,
            ));
        }
        Ok(())
    })
    .unwrap();
    let capped = app.run_tool("list_reminders", Some(json!({})));
    assert!(capped.contains("共 36 条（仅显示前 30 条）"), "{capped}");
    app.worker = None;
    assert_eq!(
        app.run_tool("cancel_reminder", Some(json!({"id": "r3"}))),
        "后台线程不在，提醒没取消"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
