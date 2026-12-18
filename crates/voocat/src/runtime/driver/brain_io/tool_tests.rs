//! 大模型仅工具回复、常驻确认气泡与定时提醒参数校验单元测试。

use whisker_core::{event::Event, geom::Point, time::MonoMs};
use whisker_platform::{
    info::SensorReport,
    surface::{Surface, UiEvent},
};
use whisker_render::frame::Frame;

use crate::runtime::tests as rt_tests;

#[test]
fn tool_only_chat_replies_cover_reminder_memory_body_and_empty_fallback() {
    use crate::runtime::brain::{Ask, Brain, Memory};
    use whisker_llm::{ChatOutcome, ToolCall};

    let dir = std::env::temp_dir().join(format!("voocat-tool-only-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    let (mut app, _rx) = rt_tests::app(rt_tests::monitors(), Point::new(0, 0), None);
    app.reminders_path = dir.join("reminders.json");
    app.brain = Some(Brain::fake(Memory::default(), |_| unreachable!()));
    let now = app.clock.mono();

    // 1. 1 分钟提醒 tool_only 成功：不报走神，给出自然确认语。
    app.use_brain_reply(
        Ask::Chat {
            text: "一分钟后提醒我。".into(),
        },
        ChatOutcome {
            content: String::new(),
            tool_calls: vec![ToolCall::new(
                "t1",
                "set_reminder",
                r#"{"text":"喝水","every_minutes":1}"#,
            )],
            ..ChatOutcome::default()
        },
    );
    assert_eq!(app.world.speech(now), Some("好呀，记下啦，到点我叫你～"));

    // 2. set_reminder 参数被拒：如实告知原因，不报走神。
    app.use_brain_reply(
        Ask::Chat {
            text: "零分钟后提醒我".into(),
        },
        ChatOutcome {
            content: String::new(),
            tool_calls: vec![ToolCall::new(
                "t2",
                "set_reminder",
                r#"{"text":"喝水","every_minutes":0}"#,
            )],
            ..ChatOutcome::default()
        },
    );
    let err_line = app.world.speech(now).unwrap();
    assert!(
        err_line.starts_with("喵，提醒没设上：") && !err_line.contains("走神"),
        "{err_line}"
    );

    // 3. remember / forget / 动作类 tool_only 均给自然确认语。
    app.use_brain_reply(
        Ask::Chat {
            text: "记住我喜欢乌龙茶".into(),
        },
        ChatOutcome {
            content: String::new(),
            tool_calls: vec![ToolCall::new("t3", "remember", r#"{"note":"喜欢乌龙茶"}"#)],
            ..ChatOutcome::default()
        },
    );
    assert_eq!(app.world.speech(now), Some("记在小本本上啦～"));

    app.use_brain_reply(
        Ask::Chat {
            text: "忘掉乌龙茶".into(),
        },
        ChatOutcome {
            content: String::new(),
            tool_calls: vec![ToolCall::new("t4", "forget", r#"{"needle":"乌龙茶"}"#)],
            ..ChatOutcome::default()
        },
    );
    assert_eq!(app.world.speech(now), Some("忘掉啦～"));

    app.use_brain_reply(
        Ask::Chat {
            text: "伸个懒腰".into(),
        },
        ChatOutcome {
            content: String::new(),
            tool_calls: vec![ToolCall::new("t5", "stretch", "{}")],
            ..ChatOutcome::default()
        },
    );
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
    use crate::runtime::brain::{Ask, Brain, Memory};
    use whisker_core::mind::ReminderSchedule;
    use whisker_llm::{ChatOutcome, ToolCall};

    let dir = std::env::temp_dir().join(format!("voocat-set-reminder-r16-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (mut app, _rx) = rt_tests::app(rt_tests::monitors(), Point::new(0, 0), None);
    app.reminders_path = dir.join("reminders.json");
    app.brain = Some(Brain::fake(Memory::default(), |_| unreachable!()));
    let now = app.clock.mono();
    let call = |app: &mut crate::runtime::App, args: &str| {
        app.use_brain_reply(
            Ask::Chat {
                text: "提醒".into(),
            },
            ChatOutcome {
                content: String::new(),
                tool_calls: vec![ToolCall::new("t", "set_reminder", args)],
                ..ChatOutcome::default()
            },
        );
    };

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
    use crate::runtime::brain::{Ask, Brain, Memory, MemoryTier, tool_defs};
    use serde_json::json;
    use whisker_llm::{ChatOutcome, ToolCall};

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
        app.use_brain_reply(
            Ask::Chat {
                text: "记住这条".into(),
            },
            ChatOutcome {
                content: String::new(),
                tool_calls: vec![ToolCall::new("m", "remember", args)],
                ..ChatOutcome::default()
            },
        );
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
