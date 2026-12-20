//! 大模型仅工具回复、常驻确认气泡与记忆分级工具单元测试。

use whisker_core::{event::Event, geom::Point, time::MonoMs};
use whisker_platform::{
    info::SensorReport,
    surface::{Surface, UiEvent},
};
use whisker_render::frame::Frame;

use crate::runtime::tests as rt_tests;

mod reminders;

pub(super) fn invoke_tool(app: &mut crate::runtime::App, name: &str, args: &str) {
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
fn react_mood_and_expanded_body_tools_close_four_way_loop() {
    use crate::runtime::brain::{Ask, Brain, Memory};
    use whisker_core::behavior::Behavior;
    use whisker_llm::{ChatOutcome, ToolCall};

    let (mut app, _rx) = rt_tests::app(rt_tests::monitors(), Point::new(0, 0), None);
    app.brain = Some(Brain::fake(Memory::default(), |_| unreachable!()));

    // 1. 扩展动作工具在空闲态可驱动内核进入对应行为；nap 在已摆猫窝时走 NapInNest，未摆时自然退化为犯困打哈欠。
    for (tool, expected) in [
        ("knead", Behavior::Knead),
        ("groom", Behavior::Groom),
        ("yawn", Behavior::Yawn),
        ("nap", Behavior::Yawn),
    ] {
        let (mut fresh, _fresh_rx) = rt_tests::app(rt_tests::monitors(), Point::new(0, 0), None);
        fresh.brain = Some(Brain::fake(Memory::default(), |_| unreachable!()));
        invoke_tool(&mut fresh, tool, "{}");
        assert_eq!(
            fresh.world.behavior(),
            expected,
            "工具 {tool} 应触发 {expected:?}"
        );
    }
    {
        let (mut nested, _nested_rx) = rt_tests::app(rt_tests::monitors(), Point::new(0, 0), None);
        nested.brain = Some(Brain::fake(Memory::default(), |_| unreachable!()));
        let x = nested.world.pos.x;
        nested.feed(vec![Event::PlaceNest(Some(x))]).unwrap();
        invoke_tool(&mut nested, "nap", "{}");
        assert!(
            nested.world.nest_occupied(),
            "已摆猫窝时 nap 应触发入窝蜷睡"
        );
    }

    // 2. react_mood 注入有界情绪脉冲并温和推动性格微演化；同轮重复调用会被 BODY_TOOLS 去重。
    let before_aff = app.world.personality().affectionate;
    app.use_brain_reply(
        Ask::Chat {
            text: "你今天真乖".into(),
        },
        ChatOutcome {
            content: "哼，夸我我也要蹭蹭你。".into(),
            tool_calls: vec![
                ToolCall::new("m1", "react_mood", r#"{"mood":"joy","intensity":0.95}"#),
                ToolCall::new("m2", "react_mood", r#"{"mood":"joy","intensity":0.50}"#),
            ],
            ..ChatOutcome::default()
        },
    );
    // 0.95 被钳制到 0.60，且第二次同轮调用被拦下，总 joy 仅增一次 <= 0.60。
    assert!(
        (app.world.affect().joy - 0.60).abs() < 1e-4,
        "affect={:?}",
        app.world.affect()
    );
    assert!(
        app.world.personality().affectionate > before_aff,
        "积极对话应温和提升粘人度"
    );

    // 3. 显著情绪脉冲（>= 0.30）会脱敏写入 chat-affect.json 并出现在今日回顾，轻微脉冲（< 0.30）不写盘。
    let affect_dir =
        std::env::temp_dir().join(format!("voocat-react-mood-log-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&affect_dir);
    std::fs::create_dir_all(&affect_dir).unwrap();
    app.dirs = whisker_core::paths::AppDirs {
        home: affect_dir.clone(),
    };
    let now = app.clock.mono();
    let offset = app.local_offset(now);
    let (today, _) = whisker_core::time::local_parts(app.clock.unix(), offset);

    let (ok_mild, _) = app.run_tool_outcome(
        "react_mood",
        Some(serde_json::json!({"mood": "fear", "intensity": 0.20})),
    );
    assert!(ok_mild);
    assert_eq!(
        crate::usage_summary::chat_affect::load(&app.dirs).today_highlight(today),
        None
    );

    let (ok_sig, _) = app.run_tool_outcome(
        "react_mood",
        Some(serde_json::json!({"mood": "joy", "intensity": 0.45})),
    );
    assert!(ok_sig);
    assert_eq!(
        crate::usage_summary::chat_affect::load(&app.dirs)
            .today_highlight(today)
            .as_deref(),
        Some("今天聊出开心 1 次。")
    );
    let review = app.today_review_headline(now);
    assert!(review.contains("今天聊出开心 1 次。"), "{review}");
    let _ = std::fs::remove_dir_all(&affect_dir);

    // 4. 非法 mood 参数安全报错，不污染情绪。
    let before_affect = app.world.affect();
    let (ok, note) =
        app.run_tool_outcome("react_mood", Some(serde_json::json!({"mood": "unknown"})));
    assert!(!ok, "{note}");
    assert_eq!(app.world.affect(), before_affect);
}
