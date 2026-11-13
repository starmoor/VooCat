//! 运行时大模型回包处理、快捷聊天门控与日志脱敏单元测试。

use std::sync::{Arc, Mutex};
use whisker_core::{event::Event, geom::Point, time::MonoMs};
use whisker_platform::{
    headless::HeadlessPlatform,
    info::{ForegroundInfo, MemoryInfo, Monitor, RawWindow, SensorReport, SessionInfo},
    platform::{ControlListener, NamedLock, Platform},
    surface::{Surface, UiEvent},
};
use whisker_render::frame::Frame;

use crate::runtime::{MAX_CHAT_CHARS, tests as rt_tests};

#[derive(Default)]
struct ChatLog {
    opens: Vec<(Point, String)>,
    closes: usize,
    updates: Vec<(bool, String)>,
    queued: Vec<String>,
}
struct MockChat(Mutex<ChatLog>);

macro_rules! fwd_plat {
    ($(fn $n:ident(&self $(, $a:ident: $t:ty)*) -> $r:ty;)*) => {
        $(fn $n(&self $(, $a: $t)*) -> $r { HeadlessPlatform.$n($($a),*) })*
    };
}

impl Platform for MockChat {
    fn name(&self) -> &'static str {
        "mock-chat"
    }
    fwd_plat! {
        fn monitors(&self) -> std::io::Result<Vec<Monitor>>;
        fn cursor_pos(&self) -> std::io::Result<Point>;
        fn session(&self) -> std::io::Result<SessionInfo>;
        fn memory(&self) -> std::io::Result<MemoryInfo>;
        fn open_surface(&self, p: Point, s: Point) -> std::io::Result<Box<dyn Surface>>;
        fn open_control(&self, id: &str) -> std::io::Result<Box<dyn ControlListener>>;
        fn control_request(&self, id: &str, l: &str) -> std::io::Result<String>;
        fn local_offset_secs(&self, u: whisker_core::time::UnixMs) -> i32;
        fn capture_region(&self, r: whisker_core::geom::Rect) -> std::io::Result<Frame>;
        fn left_button_down(&self) -> std::io::Result<bool>;
        fn foreground(&self) -> std::io::Result<Option<ForegroundInfo>>;
        fn focused_is_password(&self) -> std::io::Result<bool>;
        fn visible_windows(&self) -> std::io::Result<Vec<RawWindow>>;
        fn last_input_ms(&self) -> std::io::Result<u64>;
        fn boot_time(&self) -> std::io::Result<whisker_core::time::UnixMs>;
        fn try_lock(&self, name: &str) -> std::io::Result<Option<Box<dyn NamedLock>>>;
    }
    fn open_chat_input(&self, a: Point, h: &str) -> std::io::Result<()> {
        self.0.lock().unwrap().opens.push((a, h.into()));
        Ok(())
    }
    fn close_chat_input(&self) {
        self.0.lock().unwrap().closes += 1;
    }
    fn update_chat_input(&self, b: bool, h: &str) {
        self.0.lock().unwrap().updates.push((b, h.into()));
    }
    fn drain_chat_input(&self) -> Vec<String> {
        std::mem::take(&mut self.0.lock().unwrap().queued)
    }
}

#[test]
fn quick_chat_gates_and_filters_submissions() {
    let plat = Arc::new(MockChat(Mutex::new(ChatLog::default())));
    let (mut app, _) = rt_tests::app(rt_tests::monitors(), Point::new(120, 240), None);
    app.platform = plat.clone();
    app.open_quick_chat();
    plat.0.lock().unwrap().queued =
        vec!["   ".into(), "喵".repeat(MAX_CHAT_CHARS + 1), "早安".into()];
    app.poll_quick_chat();
    let log = plat.0.lock().unwrap();
    assert_eq!((log.opens.len(), log.opens[0].0), (1, app.world.pos));
    assert!(log.updates.len() == 3 && log.updates[1].1.contains("最多"));
    assert!(log.updates[2].1.contains("没配大模型"));
    drop(log);
    app.exit_code = Some(0);
    app.open_quick_chat();
    assert!(plat.0.lock().unwrap().opens.len() == 1 && plat.0.lock().unwrap().closes >= 1);
    app.exit_code = None;
    app.feed(vec![Event::OnboardStart {
        act: whisker_core::onboard::OnboardAct::Package,
        replay: true,
        name: "小橘".into(),
        now: MonoMs(10),
    }])
    .unwrap();
    plat.0.lock().unwrap().queued.push("你好".into());
    app.poll_quick_chat();
    assert!(plat.0.lock().unwrap().queued.is_empty() && plat.0.lock().unwrap().closes >= 2);
}

#[test]
fn double_click_opens_quick_chat_on_body_and_falls_back_when_blocked() {
    struct OneShot(Vec<UiEvent>);
    macro_rules! ok_fn {
        (ref $(fn $n:ident(&self) -> $r:ty = $v:expr;)*) => { $(fn $n(&self) -> $r { $v })* };
        ($(fn $n:ident(&mut self $(, $a:ident: $t:ty)*) -> $r:ty = $v:expr;)*) => {
            $(fn $n(&mut self $(, $a: $t)*) -> $r { $v })*
        };
    }
    impl Surface for OneShot {
        fn drain(&mut self) -> Vec<UiEvent> {
            std::mem::take(&mut self.0)
        }
        ok_fn! { ref
            fn rect(&self) -> std::io::Result<whisker_core::geom::Rect> = Ok(whisker_core::geom::Rect::new(0, 0, 192, 288));
            fn dpi_scale(&self) -> f32 = 1.0;
            fn snapshot(&self) -> std::io::Result<Frame> = Err(std::io::Error::other("mock"));
        }
        ok_fn! {
            fn pump(&mut self, _t: u32) -> bool = true;
            fn start_sensors(&mut self) -> std::io::Result<SensorReport> = Err(std::io::Error::other("mock"));
            fn present(&mut self, _f: &Frame) -> std::io::Result<()> = Ok(());
            fn move_to(&mut self, _p: Point) -> std::io::Result<()> = Ok(());
            fn set_click_through(&mut self, _o: bool) -> std::io::Result<()> = Ok(());
            fn capture_mouse(&mut self, _o: bool) -> () = ();
            fn popup_menu(&mut self, _i: &[&str]) -> std::io::Result<Option<usize>> = Ok(None);
            fn rearm_sensors(&mut self) -> std::io::Result<()> = Ok(());
        }
    }
    let plat = Arc::new(MockChat(Mutex::new(ChatLog::default())));
    let (mut app, _) = rt_tests::app(rt_tests::monitors(), Point::new(10, 20), None);
    app.platform = plat.clone();
    let (bx, by) = (0..app.frame.height as i32)
        .flat_map(|y| (0..app.frame.width as i32).map(move |x| (x, y)))
        .find(|&(x, y)| app.on_body(Point::new(10 + x, 20 + y)))
        .expect("首帧应包含宠物不透明像素");
    let dbl = UiEvent::LeftDoubleClick { x: bx, y: by };
    app.surface = Some(Box::new(OneShot(vec![dbl])));
    assert!(app.collect_ui().is_empty() && plat.0.lock().unwrap().opens.len() == 1);
    app.exit_code = Some(0);
    app.surface = Some(Box::new(OneShot(vec![dbl])));
    assert!(matches!(
        app.collect_ui().as_slice(),
        [Event::DragStart { .. }]
    ));
    assert_eq!(plat.0.lock().unwrap().opens.len(), 1);
}

#[test]
fn use_brain_reply_redacts_tool_and_skipped_react_logs() {
    use crate::runtime::brain::{Ask, Brain, Memory};
    use whisker_core::{
        logging::{LogLevel, Logger},
        mind::Reason,
    };
    use whisker_llm::{ChatOutcome, ToolCall};

    let secret = "custom-brain-secret-7788";
    let log_path =
        std::env::temp_dir().join(format!("voocat-brain-io-redact-{}.log", std::process::id()));
    let _ = std::fs::remove_file(&log_path);
    let (mut app, _rx) = rt_tests::app(rt_tests::monitors(), Point::new(0, 0), None);
    app.logger = Logger::to_file(LogLevel::Info, &log_path).unwrap();
    app.brain = Some(Brain::fake_with_secret(
        "glm-5.4",
        secret,
        Memory::default(),
        |_| unreachable!(),
    ));
    app.world.say("气泡里正说着别的话", app.clock.mono(), 6000);
    let outcome = ChatOutcome {
        content: format!("喝水啦 api_key=leak-kv-1 {secret} sk-reactsecret999"),
        tool_calls: vec![
            ToolCall::new(
                "t1",
                format!("unknown_{secret}"),
                format!(r#"{{"note":"Bearer leak-tok-2","api_key":"{secret}"}}"#),
            ),
            ToolCall::new("t2", "remember", r#"{"note":"x-goog-api-key: g-leak-3"}"#),
        ],
        ..ChatOutcome::default()
    };
    app.use_brain_reply(
        Ask::React {
            reason: Reason::Water,
            fallback: "喝水".into(),
            ms: 5000,
        },
        outcome,
    );
    drop(app.logger);
    let text = std::fs::read_to_string(&log_path).unwrap();
    let _ = std::fs::remove_file(&log_path);
    assert!(text.contains("气泡里正说着别的"), "{text}");
    assert!(text.contains("\"target\":\"tool\""), "{text}");
    for bad in [
        secret,
        "leak-kv-1",
        "sk-reactsecret999",
        "leak-tok-2",
        "g-leak-3",
    ] {
        assert!(!text.contains(bad), "leaked {bad} in {text}");
    }
}

#[test]
fn brain_reply_failure_and_speak_respect_privacy_and_depart_gates() {
    use crate::runtime::brain::{Ask, Brain, Memory};
    use whisker_core::{
        behavior::Behavior,
        effect::Effect,
        mind::{Reason, SpeakTier},
        time::UnixMs,
    };
    use whisker_llm::{ChatOutcome, ToolCall, client::LlmError};

    let (mut app, _rx) = rt_tests::app(rt_tests::monitors(), Point::new(0, 0), None);
    app.brain = Some(Brain::fake(Memory::default(), |_| unreachable!()));
    let t = app.clock.mono();
    app.world
        .debug_trigger_behavior(Behavior::Sleep, t)
        .unwrap();
    app.world.handle(Event::PasswordFocus {
        focused: true,
        now: t,
    });

    let make_outcome = || ChatOutcome {
        content: "吵醒你".into(),
        tool_calls: vec![ToolCall::new("t1", "remember", r#"{"note":"不应记住"}"#)],
        ..ChatOutcome::default()
    };
    app.use_brain_reply(
        Ask::Chat {
            text: "在吗".into(),
        },
        make_outcome(),
    );
    assert!(app.world.speech(t).is_none());
    assert_eq!(app.world.behavior(), Behavior::Sleep);
    assert!(app.brain.as_ref().unwrap().memory.notes.is_empty());

    app.handle_brain_failure(
        Ask::Chat {
            text: "在吗".into(),
        },
        &LlmError::Transport("boom".into()),
    );
    assert!(app.world.speech(t).is_none());
    assert_eq!(app.world.behavior(), Behavior::Sleep);

    app.world.handle(Event::PasswordFocus {
        focused: false,
        now: MonoMs(t.0 + 10),
    });
    app.world.handle(Event::Menu {
        item: whisker_core::world::MENU_QUIT,
        now: MonoMs(t.0 + 20),
    });
    assert!(app.world.is_departing());
    assert!(!app.can_show_flavor(MonoMs(t.0 + 20)));
    app.execute(Effect::Speak {
        reason: Reason::Water,
        text: "喝水".into(),
        ms: 5000,
    })
    .unwrap();
    assert_ne!(Reason::Water.speak_tier(), SpeakTier::Flavor);
    assert!(app.world.speech(MonoMs(t.0 + 20)).is_none());
    app.use_brain_reply(
        Ask::Chat {
            text: "拜拜".into(),
        },
        make_outcome(),
    );
    assert!(app.brain.as_ref().unwrap().memory.notes.is_empty());

    // B-P1-3: Depart 期忽略非核心右键菜单操作（索引 0 为免打扰开关）。
    struct PickMenu0;
    impl Surface for PickMenu0 {
        fn drain(&mut self) -> Vec<UiEvent> {
            vec![]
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
            Ok(Some(0))
        }
        fn rearm_sensors(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let dnd_before = app.settings.do_not_disturb;
    app.surface = Some(Box::new(PickMenu0));
    app.open_context_menu().unwrap();
    assert_eq!(app.settings.do_not_disturb, dnd_before);

    // B-P1-2: 读档补算前先注入 LocalHour，冷启动离线补算可按跨相位切片执行而非回退 NEUTRAL。
    let mut profile = crate::profile::Profile::from_snapshot(
        &app.world.snapshot(),
        UnixMs(app.clock.unix().0.saturating_sub(6 * 3_600_000)),
    );
    profile.needs[2] = 50.0;
    let (mut app_neutral, _) = rt_tests::app(rt_tests::monitors(), Point::new(0, 0), None);
    app_neutral.load_saved(Some(&profile), None).unwrap();
    assert_eq!(app_neutral.world.local_hour(), None);
    let (mut app_phase, _) = rt_tests::app(rt_tests::monitors(), Point::new(0, 0), None);
    app_phase.feed(vec![Event::LocalHour { hour: 2 }]).unwrap();
    app_phase.load_saved(Some(&profile), None).unwrap();
    assert_eq!(app_phase.world.local_hour(), Some(2));
}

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
