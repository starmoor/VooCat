//! 运行时主循环的测试：假窗口配 headless 平台，搭出不碰 OS 的实例。

use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    rc::Rc,
};

use whisker_platform::headless::HeadlessPlatform;
use whisker_platform::surface::UiEvent;

use super::*;

/// 假窗口背后的脚本：测试往里塞事件，窗口倒出来；弹过几次菜单也记在这里。
#[derive(Default)]
struct Script {
    inbox: RefCell<VecDeque<UiEvent>>,
    menus: Cell<usize>,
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

    fn move_to(&mut self, _pos: Point) -> io::Result<()> {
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
