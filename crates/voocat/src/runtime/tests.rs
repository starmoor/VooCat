//! 运行时主循环的测试：假窗口配 headless 平台，搭出不碰 OS 的实例。

use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    rc::Rc,
};

use whisker_platform::headless::HeadlessPlatform;
use whisker_platform::surface::UiEvent;

use super::*;

/// 假窗口背后的脚本：测试往里塞事件，窗口倒出来；弹过几次菜单、被挪到过哪里也记在这里。
#[derive(Default)]
struct Script {
    inbox: RefCell<VecDeque<UiEvent>>,
    menus: Cell<usize>,
    moves: RefCell<Vec<Point>>,
}

struct FakeSurface(Rc<Script>);

impl Surface for FakeSurface {
    fn pump(&mut self, _timeout_ms: u32) -> bool {
        true
    }

    fn start_sensors(&mut self) -> io::Result<SensorReport> {
        Ok(SensorReport {
            input: true,
            keyboard: true,
            foreground: true,
            session: true,
        })
    }

    fn drain(&mut self) -> Vec<UiEvent> {
        self.0.inbox.borrow_mut().drain(..).collect()
    }

    fn rect(&self) -> io::Result<Rect> {
        Ok(Rect::new(0, 0, 192, 288))
    }

    fn present(&mut self, _frame: &Frame) -> io::Result<()> {
        Ok(())
    }

    fn move_to(&mut self, pos: Point) -> io::Result<()> {
        self.0.moves.borrow_mut().push(pos);
        Ok(())
    }

    fn set_click_through(&mut self, _on: bool) -> io::Result<()> {
        Ok(())
    }

    fn capture_mouse(&mut self, _on: bool) {}

    fn popup_menu(&mut self, _items: &[&str]) -> io::Result<Option<usize>> {
        self.0.menus.set(self.0.menus.get() + 1);
        Ok(None)
    }

    fn dpi_scale(&self) -> f32 {
        1.0
    }

    fn snapshot(&self) -> io::Result<Frame> {
        Err(io::Error::other("fake"))
    }
}

pub(super) fn monitors() -> Vec<Monitor> {
    vec![Monitor {
        bounds: Rect::new(0, 0, 1920, 1080),
        work: Rect::new(0, 0, 1920, 1040),
        primary: true,
    }]
}

/// 一个不碰 OS 的实例：平台是 headless，真实光标停在原点，窗口开在 `pos`。
pub(super) fn app(
    monitors: Vec<Monitor>,
    pos: Point,
    surface: Option<Box<dyn Surface>>,
) -> (App, Receiver<ControlRequest>) {
    let (control_tx, control_rx) = mpsc::channel();
    drop(control_tx);
    let clock = Clock::new();
    let look = Look::orange();
    // 与 run 一样：窗口按整窗开，上面 96 留给气泡。
    let frame = first_frame(&look, 1.0).unwrap();
    let size = Point::new(frame.width as i32, frame.height as i32);
    let work = Monitor::primary(&monitors)
        .map(|m| m.work)
        .unwrap_or_default();
    let app = App {
        id: "test".into(),
        platform: Arc::new(HeadlessPlatform),
        surface,
        world: World::new(pos, size, work, 7),
        look,
        font: None,
        scale: 1.0,
        scale_pinned: true,
        frame,
        logger: Logger::stderr(LogLevel::Error),
        clock,
        monitors,
        monitor: 0,
        drag_anchor: None,
        cursor_warned: false,
        idle_warned: false,
        snapshot_warned: false,
        cursor_override: None,
        focus_dirty: false,
        last_snapshot: MonoMs(0),
        usage_log: None,
        usage_lock: None,
        relayout_requested: false,
        idle_override: None,
        focus_override: None,
        clock_override: None,
        sensors: None,
        frames: 0,
        started: MonoMs(0),
        exit_code: None,
        profile_path: std::path::PathBuf::from("/tmp/voocat-test/profile.json"),
        reminders_path: std::path::PathBuf::from("/tmp/voocat-test/reminders.json"),
        last_save: MonoMs(0),
        brain: None,
        memory_without_brain: super::brain::Memory::default(),
        last_speech: None,
        last_behavior: None,
        dirs: AppDirs {
            home: std::path::PathBuf::from("/tmp/voocat-test"),
        },
        log_path: String::new(),
    };
    (app, control_rx)
}

/// 带 fake 窗口的实例，脚本一并交回给测试接着用。
fn app_with_window(inbox: Vec<UiEvent>) -> (App, Receiver<ControlRequest>, Rc<Script>) {
    let script = Rc::new(Script {
        inbox: RefCell::new(inbox.into()),
        menus: Cell::new(0),
        ..Script::default()
    });
    let (app, rx) = app(
        monitors(),
        Point::new(0, 0),
        Some(Box::new(FakeSurface(script.clone()))),
    );
    (app, rx, script)
}

#[test]
fn drag_counts_only_moves_after_the_press_and_keeps_the_last() {
    let (mut app, rx, _script) = app_with_window(vec![
        // 按下之前的移动不算拖动。
        UiEvent::Cursor { x: 10, y: 10 },
        UiEvent::LeftDown { x: 100, y: 100 },
        UiEvent::Cursor { x: 130, y: 140 },
        // 一个批次里攒了几条，只取最后一条。
        UiEvent::Cursor { x: 160, y: 180 },
    ]);
    let mut last_tick = None;
    app.step(&rx, &mut last_tick).unwrap();
    assert_eq!(app.world.pos, Point::new(60, 80));
}

#[test]
fn left_up_without_press_does_nothing() {
    let (mut app, rx, script) = app_with_window(vec![
        UiEvent::Cursor { x: 50, y: 50 },
        UiEvent::LeftUp { x: 50, y: 50 },
    ]);
    let mut last_tick = None;
    app.step(&rx, &mut last_tick).unwrap();
    assert_eq!(app.world.pos, Point::new(0, 0));
    // 松开之后的移动也不会拖着窗口走。
    script
        .inbox
        .borrow_mut()
        .push_back(UiEvent::Cursor { x: 90, y: 90 });
    app.step(&rx, &mut last_tick).unwrap();
    assert_eq!(app.world.pos, Point::new(0, 0));
}

#[test]
fn right_click_during_drag_never_opens_the_menu() {
    let (mut app, rx, script) = app_with_window(vec![
        UiEvent::LeftDown { x: 10, y: 10 },
        UiEvent::RightUp { x: 10, y: 10 },
        UiEvent::Cursor { x: 40, y: 30 },
        UiEvent::LeftUp { x: 40, y: 30 },
        UiEvent::RightUp { x: 40, y: 30 },
    ]);
    let mut last_tick = None;
    app.step(&rx, &mut last_tick).unwrap();
    // 拖动途中那次被吞掉，松手之后那次照常弹。
    assert_eq!(script.menus.get(), 1);
    // 拖动没有被打断，窗口跟到了最后的位置。
    assert_eq!(app.world.pos, Point::new(30, 20));
}

#[test]
fn hit_test_uses_the_position_after_the_drag() {
    // 头在整窗里的 (134, 96 + 66) 是实心的。
    let (mut app, rx, _script) = app_with_window(vec![
        UiEvent::LeftDown { x: 34, y: 162 },
        UiEvent::Cursor { x: 134, y: 262 },
        UiEvent::LeftUp { x: 134, y: 262 },
    ]);
    app.cursor_override = Some((Point::new(234, 262), MonoMs(u64::MAX)));
    let mut last_tick = None;
    app.step(&rx, &mut last_tick).unwrap();
    assert_eq!(app.world.pos, Point::new(100, 100));
    // 光标压在挪动之后的头上，不该穿透。
    assert!(!app.world.click_through());
}

#[test]
fn tick_only_when_the_frame_is_due() {
    let (mut app, rx) = app(monitors(), Point::new(0, 0), None);
    let mut last_tick = None;
    app.step(&rx, &mut last_tick).unwrap();
    assert_eq!(app.frames, 1);
    // 紧接着再跑一轮，比如被一条窗口消息叫醒：只轮询，不多画。
    app.step(&rx, &mut last_tick).unwrap();
    assert_eq!(app.frames, 1);
}

#[test]
fn quit_stops_the_round_before_drawing_again() {
    let (mut app, rx, _script) = app_with_window(vec![UiEvent::Close]);
    let mut last_tick = None;
    app.step(&rx, &mut last_tick).unwrap();
    assert_eq!(app.exit_code, Some(0));
    assert_eq!(app.frames, 0);
}

#[test]
fn starting_monitor_follows_the_window_not_the_list_order() {
    // 副屏排在主屏前面。
    let monitors = vec![
        Monitor {
            bounds: Rect::new(1920, 0, 2560, 1440),
            work: Rect::new(1920, 0, 2560, 1400),
            primary: false,
        },
        Monitor {
            bounds: Rect::new(0, 0, 1920, 1080),
            work: Rect::new(0, 0, 1920, 1040),
            primary: true,
        },
    ];
    let size = Point::new(192, 288);
    assert_eq!(monitor_of(&monitors, Point::new(1704, 724), size), 1);
    assert_eq!(monitor_of(&monitors, Point::new(3000, 100), size), 0);
    // 下标对了，布局之后窗口留在原地；写死 0 会被夹到副屏左缘。
    let (mut app, _rx) = app(monitors, Point::new(1704, 724), None);
    app.monitor = 1;
    app.relayout().unwrap();
    assert_eq!(app.world.pos, Point::new(1704, 724));
    // 可活动范围是所有屏幕工作区的并集，窗口跨在两块屏之间也不会被夹走。
    app.monitor = 0;
    app.relayout().unwrap();
    assert_eq!(app.world.pos, Point::new(1704, 724));
}

#[test]
fn display_change_relayouts_with_a_fresh_monitor_list() {
    // 启动时只有一块小屏，窗口贴在它的右下角。
    let small = vec![Monitor {
        bounds: Rect::new(0, 0, 800, 600),
        work: Rect::new(0, 0, 800, 560),
        primary: true,
    }];
    let (mut app, rx) = app(small, Point::new(608, 272), None);
    assert_eq!(app.world.work(), Rect::new(0, 0, 800, 560));
    // headless 平台报的是 1920×1080。既没换屏也没换 DPI，但显示器确实变了，得按新列表重新布局。
    app.relayout_requested = true;
    let mut last_tick = None;
    app.step(&rx, &mut last_tick).unwrap();
    assert_eq!(app.world.work(), Rect::new(0, 0, 1920, 1040));
}

#[test]
fn restored_position_reaches_the_window_and_cli_pos_wins() {
    // 副屏排在主屏前面，存档位置落在副屏上。
    let monitors = vec![
        Monitor {
            bounds: Rect::new(1920, 0, 2560, 1440),
            work: Rect::new(1920, 0, 2560, 1400),
            primary: false,
        },
        Monitor {
            bounds: Rect::new(0, 0, 1920, 1080),
            work: Rect::new(0, 0, 1920, 1040),
            primary: true,
        },
    ];
    let script = Rc::new(Script::default());
    let (mut app, _rx) = app(
        monitors.clone(),
        Point::new(3000, 100),
        Some(Box::new(FakeSurface(script.clone()))),
    );
    app.relayout().unwrap();
    // 建内核时只拿到主屏的工作区，副屏上的位置先被夹到主屏右缘。
    assert_eq!(app.world.pos, Point::new(1728, 100));
    assert_eq!(
        *script.moves.borrow().last().unwrap(),
        Point::new(1728, 100)
    );
    let saved = crate::profile::Profile {
        version: crate::profile::VERSION,
        saved_at: 0,
        pos: (3000, 100),
        nest: (3000, 100),
        needs: [50.0; 5],
        water_mark: None,
        morning_done: None,
        memory: Vec::new(),
    };
    app.load_saved(Some(&saved), None).unwrap();
    assert_eq!(app.world.pos, Point::new(3000, 100));
    // 窗口要跟上内核。只改内核不改窗口，命中测试与穿透都按一个看不见的矩形算。
    assert_eq!(
        *script.moves.borrow().last().unwrap(),
        Point::new(3000, 100)
    );
    // 命令行给了位置就压过存档，与开窗时的优先级一致。
    app.load_saved(Some(&saved), Some((100, 200))).unwrap();
    assert_eq!(app.world.pos, Point::new(100, 200));
    assert_eq!(*script.moves.borrow().last().unwrap(), Point::new(100, 200));
    // 显示器拔了，存档位置落在所有屏幕之外：夹回工作区，窗口跟着挪到夹过的位置。
    app.monitors = monitors[1..].to_vec();
    app.load_saved(Some(&saved), None).unwrap();
    assert_eq!(app.world.pos, Point::new(1728, 100));
    assert_eq!(
        *script.moves.borrow().last().unwrap(),
        Point::new(1728, 100)
    );
}

#[test]
fn speech_is_logged_once_per_change_and_again_when_repeated() {
    let log = std::env::temp_dir().join(format!("voocat-say-{}.log", std::process::id()));
    let _ = std::fs::remove_file(&log);
    let (mut app, _rx) = app(monitors(), Point::new(10, 20), None);
    app.logger = Logger::to_file(LogLevel::Info, &log).unwrap();
    let said = |log: &std::path::Path| {
        std::fs::read_to_string(log)
            .unwrap_or_default()
            .matches("\"target\":\"say\"")
            .count()
    };
    app.world.say("喵", app.clock.mono(), 60_000);
    app.execute(whisker_core::effect::Effect::Present).unwrap();
    assert_eq!(said(&log), 1);
    // 气泡还在的这几帧不重复记。
    app.execute(whisker_core::effect::Effect::Present).unwrap();
    assert_eq!(said(&log), 1);
    // 过期后再说同一句，要再记一次。截止时刻设成零，下一帧就已经过期。
    app.world.say("喵", MonoMs(0), 0);
    app.execute(whisker_core::effect::Effect::Present).unwrap();
    assert_eq!(said(&log), 1);
    app.world.say("喵", app.clock.mono(), 60_000);
    app.execute(whisker_core::effect::Effect::Present).unwrap();
    assert_eq!(said(&log), 2);
    // 行为没变就不重复记。
    let behaviors = std::fs::read_to_string(&log)
        .unwrap()
        .matches("\"target\":\"behavior\"")
        .count();
    assert_eq!(behaviors, 1);
    let _ = std::fs::remove_file(&log);
}

#[test]
fn window_is_always_the_full_scene() {
    // 窗口一开就是整窗，说话不改尺寸，猫不会在开口时上下跳。
    let first = first_frame(&Look::orange(), 1.0).unwrap();
    assert_eq!((first.width, first.height), (192, 288));
    let (mut app, _rx) = app(monitors(), Point::new(10, 20), None);
    let pose = app.world.pose(app.clock.mono());
    let frame = render(&app, &pose).unwrap();
    assert_eq!((frame.width, frame.height), (192, 288));
    app.relayout().unwrap();
    assert_eq!(app.world.size, Point::new(192, 288));
    // 内核报的头部中心带着气泡区的 96，要正好落在画出来的头上，否则视线追的是错的点。
    let head = app.world.head_center();
    let local = Point::new(head.x - app.world.pos.x, head.y - app.world.pos.y);
    assert_eq!(local, Point::new(129, 96 + 69));
    assert!(frame.is_opaque_at(local.x, local.y));
    // 测试环境不一定有中文字体，有就再验说话这条路。
    let Ok(font) = Font::load_system() else {
        return;
    };
    app.font = Some(font);
    app.world.say("喵喵", app.clock.mono(), 60_000);
    app.frame = render(&app, &pose).unwrap();
    assert_eq!((app.frame.width, app.frame.height), (192, 288));
    // 气泡区有像素，命中测试认它，点着气泡也算点在猫身上。
    assert!(app.on_body(Point::new(10 + 129, 20 + 60)));
}

mod brain_tests {
    use super::*;
    use crate::runtime::brain::{Ask, Brain, Memory};
    use serde_json::json;
    use whisker_core::mind::Reason;
    use whisker_llm::ChatOutcome;

    fn outcome(content: &str, tools: Vec<whisker_llm::ToolCall>) -> ChatOutcome {
        ChatOutcome {
            content: content.into(),
            tool_calls: tools,
            ..ChatOutcome::default()
        }
    }

    fn react() -> Ask {
        Ask::React {
            reason: Reason::Returned { minutes: 95 },
            fallback: "回来啦！午饭吃了什么好吃的？".into(),
            ms: 5000,
        }
    }

    /// 走一遍内核：规则版的话先说出来。
    fn say_rule_line(app: &mut App) {
        app.world
            .say("回来啦！午饭吃了什么好吃的？", app.clock.mono(), 5000);
    }

    /// 临时目录，开头先把残留清掉：上次跑到一半被打断留下的文件会让条数对不上。
    fn scratch_dir(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("voocat-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn brain_reply_follows_the_rule_line() {
        let (mut app, _rx, _script) = app_with_window(vec![]);
        app.brain = Some(Brain::fake(Memory::default(), |_| unreachable!()));
        say_rule_line(&mut app);
        app.use_brain_reply(react(), outcome("主人回来啦，消失了好久。", vec![]));
        assert_eq!(
            app.world.speech(app.clock.mono()),
            Some("主人回来啦，消失了好久。")
        );
    }

    #[test]
    fn empty_reply_keeps_the_rule_line() {
        let (mut app, _rx, _script) = app_with_window(vec![]);
        app.brain = Some(Brain::fake(Memory::default(), |_| unreachable!()));
        say_rule_line(&mut app);
        app.use_brain_reply(react(), outcome("   ", vec![]));
        assert_eq!(
            app.world.speech(app.clock.mono()),
            Some("回来啦！午饭吃了什么好吃的？")
        );
    }

    #[test]
    fn repeating_the_rule_line_verbatim_is_not_said_again() {
        let (mut app, _rx, _script) = app_with_window(vec![]);
        app.brain = Some(Brain::fake(Memory::default(), |_| unreachable!()));
        // 规则版的话早说过，气泡已经收了。
        app.world.say("回来啦！午饭吃了什么好吃的？", MonoMs(0), 0);
        assert_eq!(app.world.speech(app.clock.mono()), None);
        app.use_brain_reply(react(), outcome(" 回来啦！午饭吃了什么好吃的？ ", vec![]));
        assert_eq!(app.world.speech(app.clock.mono()), None);
        // 换了说法才值得再说一遍，哪怕规则版的那句已经收了。
        app.use_brain_reply(react(), outcome("主人回来啦～", vec![]));
        assert_eq!(app.world.speech(app.clock.mono()), Some("主人回来啦～"));
    }

    #[test]
    fn reply_with_only_a_tool_does_the_tool_and_keeps_the_rule_line() {
        let (mut app, _rx, _script) = app_with_window(vec![]);
        app.brain = Some(Brain::fake(Memory::default(), |_| unreachable!()));
        say_rule_line(&mut app);
        let tool = whisker_llm::ToolCall::new("c1", "stretch", "{}");
        app.use_brain_reply(react(), outcome("", vec![tool]));
        assert_eq!(
            app.world.speech(app.clock.mono()),
            Some("回来啦！午饭吃了什么好吃的？")
        );
        assert_eq!(
            app.world.behavior(),
            whisker_core::behavior::Behavior::Stretch
        );
    }

    #[test]
    fn failed_request_only_logs() {
        let (mut app, rx, _script) = app_with_window(vec![]);
        let log = std::env::temp_dir().join(format!("voocat-llm-fail-{}.log", std::process::id()));
        let _ = std::fs::remove_file(&log);
        app.logger = Logger::to_file(LogLevel::Info, &log).unwrap();
        app.brain = Some(Brain::fake(Memory::default(), |_| {
            Err(whisker_llm::client::LlmError::Status(
                402,
                "余额不足".into(),
            ))
        }));
        say_rule_line(&mut app);
        let local = app.local_now();
        assert!(app.brain.as_mut().unwrap().ask(&app.world, local, react()));
        // 等应答线程把失败还回来，中间主循环照常走。
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        let mut last_tick = None;
        while app.brain.as_ref().unwrap().pending_count() > 0 {
            assert!(std::time::Instant::now() < deadline, "应答线程没回话");
            thread::sleep(std::time::Duration::from_millis(5));
            app.step(&rx, &mut last_tick).unwrap();
        }
        // 规则版的话还在，没有多说也没有少说；失败记了一笔带原因的日志。
        assert_eq!(
            app.world.speech(app.clock.mono()),
            Some("回来啦！午饭吃了什么好吃的？")
        );
        let text = std::fs::read_to_string(&log).unwrap_or_default();
        assert!(text.contains("402"), "{text}");
        // 反应失败要说清楚后果：规则版的话已经说了，不是主人没等到回话。
        assert!(text.contains("规则版的话已经说了"), "{text}");
        let _ = std::fs::remove_file(&log);
    }

    #[test]
    fn body_tools_run_once_per_reply() {
        let (mut app, _rx, _script) = app_with_window(vec![]);
        app.brain = Some(Brain::fake(Memory::default(), |_| unreachable!()));
        let log = std::env::temp_dir().join(format!("voocat-body-{}.log", std::process::id()));
        let _ = std::fs::remove_file(&log);
        app.logger = Logger::to_file(LogLevel::Info, &log).unwrap();
        let before = app.world.needs();
        // 不饿还连吃十口：数值夹住了，体重却一口涨五点，一轮能从 30 吃到 76.5。
        let eats: Vec<_> = (0..10)
            .map(|i| whisker_llm::ToolCall::new(format!("c{i}"), "eat", "{}"))
            .collect();
        app.use_brain_reply(react(), outcome("", eats));
        let after = app.world.needs();
        assert_eq!(after.weight, before.weight + 1.5, "{before:?} -> {after:?}");
        assert_eq!(after.hunger, 0.0);
        // 拦下的九次每一条都留了痕。
        let text = std::fs::read_to_string(&log).unwrap_or_default();
        assert_eq!(text.matches("这一轮已经做过").count(), 9, "{text}");
        // 不同的动作互不占位，一轮里各做一次。
        let tools = vec![
            whisker_llm::ToolCall::new("d", "drink", "{}"),
            whisker_llm::ToolCall::new("s", "stretch", "{}"),
        ];
        app.use_brain_reply(react(), outcome("", tools));
        assert_eq!(app.world.needs().thirst, 0.0);
        assert_eq!(
            app.world.behavior(),
            whisker_core::behavior::Behavior::Stretch
        );
        let _ = std::fs::remove_file(&log);
    }

    #[test]
    fn two_reminders_in_one_reply_both_land() {
        let (mut app, _rx, _script) = app_with_window(vec![]);
        app.brain = Some(Brain::fake(Memory::default(), |_| unreachable!()));
        let dir = scratch_dir("tool-twice");
        app.reminders_path = dir.join("reminders.json");
        let add = |app: &mut App, text: &str| {
            app.run_tool(
                "set_reminder",
                Some(json!({"text": text, "every_minutes": 30})),
            )
        };
        // 一轮里连加两条，落盘只隔几毫秒。模型看不到工具的结果，撞号不能丢第二条。
        let first = add(&mut app, "看看远处");
        let second = add(&mut app, "站起来走走");
        assert!(first.starts_with("加了一条提醒"), "{first}");
        assert!(second.starts_with("加了一条提醒"), "{second}");
        let entries = crate::reminders::load(&app.reminders_path).unwrap();
        assert_eq!(entries.len(), 2);
        assert_ne!(entries[0].id, entries[1].id);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn echoing_the_cut_rule_line_is_not_said_again() {
        let (mut app, _rx, _script) = app_with_window(vec![]);
        app.brain = Some(Brain::fake(Memory::default(), |_| unreachable!()));
        // 手动提醒可以很长，屏幕上只显示截断的那句。规则版的早说完了。
        let long = "喵".repeat(60);
        let ask = Ask::React {
            reason: Reason::Reminder { id: "r1".into() },
            fallback: long.clone(),
            ms: 6000,
        };
        app.use_brain_reply(
            ask.clone(),
            outcome(&whisker_core::world::fit_speech(&long), vec![]),
        );
        assert_eq!(
            app.world.speech(app.clock.mono()),
            None,
            "截断版在屏幕上就是同一句话"
        );
        // 换了说法才值得说。
        app.use_brain_reply(ask, outcome("该看看远处啦", vec![]));
        assert_eq!(app.world.speech(app.clock.mono()), Some("该看看远处啦"));
    }

    #[test]
    fn remember_and_forget_tools_touch_memory() {
        let (mut app, _rx, _script) = app_with_window(vec![]);
        app.brain = Some(Brain::fake(Memory::default(), |_| unreachable!()));
        assert_eq!(
            app.run_tool("remember", Some(json!({"note": "主人讨厌开会"}))),
            "记下了，现在 1 条"
        );
        assert_eq!(app.run_tool("remember", Some(json!({}))), "没给 note");
        assert_eq!(
            app.run_tool("forget", Some(json!({"needle": "开会"}))),
            "忘掉了"
        );
        assert!(app.brain.as_ref().unwrap().memory.notes.is_empty());
        assert_eq!(app.run_tool("nope", None), "不认识工具 nope");
    }

    #[test]
    fn set_reminder_tool_writes_the_file_and_reloads() {
        let (mut app, _rx, _script) = app_with_window(vec![]);
        app.brain = Some(Brain::fake(Memory::default(), |_| unreachable!()));
        let dir = scratch_dir("tool");
        app.reminders_path = dir.join("reminders.json");
        let note = app.run_tool(
            "set_reminder",
            Some(json!({"text": "看看远处", "every_minutes": 45, "from": "9:00", "to": "18:00"})),
        );
        assert!(note.starts_with("加了一条提醒"), "{note}");
        let entries = crate::reminders::load(&app.reminders_path).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].text, "看看远处");
        // 缺字段或时间写错都不落盘。
        assert_eq!(
            app.run_tool("set_reminder", Some(json!({"text": "x"}))),
            "every_minutes 要在 5 到 1440 之间"
        );
        assert!(
            app.run_tool(
                "set_reminder",
                Some(json!({"text": "x", "every_minutes": 30, "from": "9:00"}))
            )
            .contains("一起给")
        );
        assert!(
            app.run_tool(
                "set_reminder",
                Some(json!({"text": "x", "every_minutes": 30, "from": "nine", "to": "10:00"}))
            )
            .contains("不是 9:00")
        );
        // 话先清洗再判空，只剩空白的等于没给。太长的在调用侧就拦下并说出上限，不靠写盘时悄悄截。
        assert_eq!(
            app.run_tool(
                "set_reminder",
                Some(json!({"text": " \n\t ", "every_minutes": 30}))
            ),
            "没给 text"
        );
        let long = "长".repeat(crate::reminders::MAX_TEXT_CHARS + 1);
        let note = app.run_tool(
            "set_reminder",
            Some(json!({"text": long, "every_minutes": 30})),
        );
        assert!(note.contains("太长了"), "{note}");
        assert_eq!(
            crate::reminders::load(&app.reminders_path).unwrap().len(),
            1,
            "被拦下的都不落盘"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn chat_reply_is_remembered_for_next_time() {
        let (mut app, _rx, _script) = app_with_window(vec![]);
        app.brain = Some(Brain::fake(Memory::default(), |_| unreachable!()));
        app.use_brain_reply(
            Ask::Chat {
                text: "我叫小徐".into(),
            },
            outcome("记住啦，小徐。", vec![]),
        );
        assert_eq!(app.world.speech(app.clock.mono()), Some("记住啦，小徐。"));
        let history = app.brain.as_ref().unwrap().history();
        assert_eq!(history.len(), 2);
        assert_eq!(history[0].content, "我叫小徐");
        assert_eq!(history[1].role, whisker_llm::Role::Assistant);
    }

    #[test]
    fn memory_survives_the_profile_round_trip() {
        let (mut app, _rx, _script) = app_with_window(vec![]);
        app.brain = Some(Brain::fake(Memory::default(), |_| unreachable!()));
        let dir = scratch_dir("profile");
        app.profile_path = dir.join("profile.json");
        app.run_tool("remember", Some(json!({"note": "主人爱喝咖啡"})));
        app.save_profile();
        let saved = crate::profile::load(&app.profile_path)
            .unwrap()
            .expect("档案要写出来");
        assert_eq!(saved.memory, vec!["主人爱喝咖啡".to_string()]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
