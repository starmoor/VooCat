//! 大模型仅工具回复、常驻确认气泡与定时提醒参数校验单元测试。

use whisker_core::{event::Event, geom::Point, time::MonoMs};
use whisker_platform::{
    info::SensorReport,
    surface::{Surface, UiEvent},
};
use whisker_render::frame::Frame;

use crate::runtime::tests as rt_tests;

fn invoke_tool(app: &mut crate::runtime::App, name: &str, args: &str) {
    app.use_brain_reply(
        crate::runtime::brain::Ask::Chat {
            text: "测试".into(),
        },
        whisker_llm::ChatOutcome {
            content: String::new(),
            tool_calls: vec![whisker_llm::ToolCall::new("t", name, args)],
            ..whisker_llm::ChatOutcome::default()
        },
    );
}

#[test]
fn tool_only_chat_replies_cover_reminder_memory_body_and_empty_fallback() {
    use crate::runtime::brain::{Ask, Brain, Memory};
    use whisker_llm::ChatOutcome;

    let dir = std::env::temp_dir().join(format!("voocat-tool-only-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    let (mut app, _rx) = rt_tests::app(rt_tests::monitors(), Point::new(0, 0), None);
    app.reminders_path = dir.join("reminders.json");
    app.brain = Some(Brain::fake(Memory::default(), |_| unreachable!()));
    let now = app.clock.mono();

    // 1. 1 分钟提醒 tool_only 成功：不报走神，给出自然确认语。
    invoke_tool(
        &mut app,
        "set_reminder",
        r#"{"text":"喝水","every_minutes":1}"#,
    );
    assert_eq!(app.world.speech(now), Some("好呀，记下啦，到点我叫你～"));

    // 2. set_reminder 参数被拒：如实告知原因，不报走神。
    invoke_tool(
        &mut app,
        "set_reminder",
        r#"{"text":"喝水","every_minutes":0}"#,
    );
    let err_line = app.world.speech(now).unwrap();
    assert!(
        err_line.starts_with("喵，提醒没设上：") && !err_line.contains("走神"),
        "{err_line}"
    );

    // 3. remember / forget / 动作类 tool_only 均给自然确认语。
    invoke_tool(&mut app, "remember", r#"{"note":"喜欢乌龙茶"}"#);
    assert_eq!(app.world.speech(now), Some("记在小本本上啦～"));
    invoke_tool(&mut app, "forget", r#"{"needle":"乌龙茶"}"#);
    assert_eq!(app.world.speech(now), Some("忘掉啦～"));
    invoke_tool(&mut app, "stretch", "{}");
    assert_eq!(app.world.speech(now), Some("好呀～"));

    // 4. 仅当文本与工具都为空时才说“走神了”。
    app.use_brain_reply(
        Ask::Chat {
            text: "在吗".into(),
        },
        ChatOutcome::default(),
    );
    assert_eq!(app.world.speech(now), Some("喵……我刚刚走神了。"));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn ack_required_bubble_persists_until_clicked_and_blocks_drag() {
    use whisker_core::behavior::SpeechKind;
    use whisker_render::bubble::{BubbleAction, BubbleHit, BubbleRect};

    struct ClickOnce(Vec<UiEvent>);
    impl Surface for ClickOnce {
        fn drain(&mut self) -> Vec<UiEvent> {
            std::mem::take(&mut self.0)
        }
        fn rect(&self) -> std::io::Result<whisker_core::geom::Rect> {
            Ok(whisker_core::geom::Rect::new(0, 0, 192, 288))
        }
        fn dpi_scale(&self) -> f32 {
            1.0
        }
        fn snapshot(&self) -> std::io::Result<Frame> {
            Err(std::io::Error::other("mock"))
        }
        fn pump(&mut self, _: u32) -> bool {
            true
        }
        fn start_sensors(&mut self) -> std::io::Result<SensorReport> {
            Err(std::io::Error::other("mock"))
        }
        fn present(&mut self, _: &Frame) -> std::io::Result<()> {
            Ok(())
        }
        fn move_to(&mut self, _: Point) -> std::io::Result<()> {
            Ok(())
        }
        fn set_click_through(&mut self, _: bool) -> std::io::Result<()> {
            Ok(())
        }
        fn capture_mouse(&mut self, _: bool) {}
        fn popup_menu(&mut self, _: &[&str]) -> std::io::Result<Option<usize>> {
            Ok(None)
        }
        fn rearm_sensors(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    let (mut app, _rx) = rt_tests::app(rt_tests::monitors(), Point::new(100, 120), None);
    let now = app.clock.mono();
    app.world
        .say_with_kind("到点吃药啦", SpeechKind::AckRequired, now, 1000);
    // 常驻气泡永不超时。
    let far_future = MonoMs(now.0.saturating_add(86_400_000));
    assert_eq!(
        app.world.speech_bubble(far_future),
        Some(("到点吃药啦", SpeechKind::AckRequired))
    );

    // 若环境有系统字体则走完整 Present 渲染拿真实按钮矩形，否则回退手工热区验证运行时闭环。
    if let Ok(font) = whisker_render::text::Font::load_system() {
        app.font = Some(font);
        app.execute(whisker_core::effect::Effect::Present).unwrap();
        assert_eq!(app.bubble_actions.len(), 1);
    } else {
        app.bubble_actions = vec![BubbleHit {
            action: BubbleAction::Ack,
            rect: BubbleRect::new(60.0, 50.0, 68.0, 20.0),
        }];
    }
    let btn = app.bubble_actions[0].rect;
    let local_x = (btn.x + btn.w * 0.5).round() as i32;
    let local_y = (btn.y + btn.h * 0.5).round() as i32;
    let screen_pt = Point::new(app.world.pos.x + local_x, app.world.pos.y + local_y);
    assert!(app.on_body(screen_pt), "光标落在确认按钮上应解除穿透");

    app.surface = Some(Box::new(ClickOnce(vec![UiEvent::LeftDown {
        x: local_x,
        y: local_y,
    }])));
    let events = app.collect_ui();
    assert_eq!(
        events,
        vec![Event::BubbleAck],
        "点击按钮应派发 BubbleAck 而非拖动"
    );
    assert!(app.drag_anchor.is_none());
    app.feed(events).unwrap();
    assert!(
        app.world.speech(far_future).is_none(),
        "BubbleAck 应立即收起常驻气泡"
    );
}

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
fn remember_tool_handles_core_flag_and_non_bool_fallback() {
    use crate::runtime::brain::{Brain, Memory, MemoryTier, tool_defs};
    use serde_json::json;

    let defs = tool_defs();
    let remember_def = defs
        .iter()
        .find(|d| d.function.name == "remember")
        .expect("应包含 remember 工具");
    let params = remember_def
        .function
        .parameters
        .as_ref()
        .expect("remember 工具应有 parameters");
    assert_eq!(params["properties"]["core"]["type"], json!("boolean"));
    assert_eq!(params["required"], json!(["note"]));

    let (mut app, _rx) = rt_tests::app(rt_tests::monitors(), Point::new(0, 0), None);
    app.brain = Some(Brain::fake(Memory::default(), |_| unreachable!()));
    let now = app.clock.mono();
    let mut invoke = |args: &str| {
        invoke_tool(&mut app, "remember", args);
        assert_eq!(app.world.speech(now), Some("记在小本本上啦～"), "{args}");
    };

    // 使用不含核心信号词的中性句子，验证分级完全由 `core` 字段决定。
    invoke(r#"{"note":"书桌左边放着一盆绿植","core":true}"#);
    invoke(r#"{"note":"昨晚窗外飘了一会儿云","core":false}"#);
    invoke(r#"{"note":"上午在窗边晒了会儿太阳"}"#);
    invoke(r#"{"note":"下午桌角放了杯温白水","core":"yes"}"#);

    let notes = app.brain.as_ref().unwrap().memory.notes();
    assert_eq!(notes.len(), 4, "{notes:?}");
    let tier_of_substr = |needle: &str| {
        let entry = notes
            .iter()
            .find(|n| n.contains(needle))
            .unwrap_or_else(|| {
                panic!("缺少条目 {needle:?}：{notes:?}");
            });
        Memory::tier_of(entry)
    };
    assert_eq!(tier_of_substr("一盆绿植"), MemoryTier::Core);
    assert_eq!(tier_of_substr("飘了一会儿云"), MemoryTier::Routine);
    assert_eq!(tier_of_substr("晒了会儿太阳"), MemoryTier::Routine);
    assert_eq!(tier_of_substr("温白水"), MemoryTier::Routine);
}

#[test]
fn parse_at_spec_handles_absolute_local_and_hhmm_rollover() {
    use super::tools::parse_at_spec;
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
