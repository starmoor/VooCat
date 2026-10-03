//! 运行时主循环的测试：假窗口配 headless 平台，搭出不碰 OS 的实例。

use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    rc::Rc,
    sync::atomic::AtomicBool,
};

use whisker_platform::headless::HeadlessPlatform;
use whisker_platform::{info::SessionEvent, surface::UiEvent};

use super::*;

mod brain;
mod builtin;
mod llm_fail;
mod mod_tools;
mod mods;
mod onboard;

/// 假窗口背后的脚本：测试往里塞事件，窗口倒出来；弹过几次菜单、被挪到过哪里也记在这里。
#[derive(Default)]
struct Script {
    inbox: RefCell<VecDeque<UiEvent>>,
    menus: Cell<usize>,
    /// 弹出菜单默认返回的选择下标，None 表示取消。
    menu_choice: Cell<Option<usize>>,
    moves: RefCell<Vec<Point>>,
    /// 钩子被重装了几次。
    rearms: Cell<usize>,
    /// 置位后上屏失败，用来造主循环中途出错。
    fail_present: Cell<bool>,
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
        if self.0.fail_present.get() {
            return Err(io::Error::other("测试：上屏失败"));
        }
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
        Ok(self.0.menu_choice.get())
    }

    fn dpi_scale(&self) -> f32 {
        1.0
    }

    fn snapshot(&self) -> io::Result<Frame> {
        Err(io::Error::other("fake"))
    }

    fn rearm_sensors(&mut self) -> io::Result<()> {
        self.0.rearms.set(self.0.rearms.get() + 1);
        Ok(())
    }
}

pub(super) fn monitors() -> Vec<Monitor> {
    vec![Monitor {
        bounds: Rect::new(0, 0, 1920, 1080),
        work: Rect::new(0, 0, 1920, 1040),
        primary: true,
    }]
}

/// 把本地时刻钉到下午三点半，离早上好、午饭、晚饭三个时段都远，返回该用的时区偏移。
/// headless 平台的时区是 UTC，测试要是跟着真实钟点走，UTC 5 点到 11 点里每个新建的实例第一拍都说“早上好”，
/// 断言猫说了什么的测试在那六个小时里天天红。
fn neutral_offset(clock: &Clock) -> i32 {
    let (_, now) = local_parts(clock.unix(), 0);
    let want = 15 * 3600 + 1800;
    ((want as i64 - i64::from(now.0)).rem_euclid(86_400)) as i32
}

/// 一个不碰 OS 的实例：平台是 headless，真实光标停在原点，窗口开在 `pos`。
/// 本地时刻钉在下午三点半，不跟真实钟点走；要用别的时段的测试自己再设 `clock_override`。
pub(super) fn app(
    monitors: Vec<Monitor>,
    pos: Point,
    surface: Option<Box<dyn Surface>>,
) -> (App, Receiver<ControlRequest>) {
    let (control_tx, control_rx) = mpsc::channel();
    drop(control_tx);
    let clock = Clock::new();
    let clock_override = Some((neutral_offset(&clock), MonoMs(u64::MAX)));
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
        last_hub_check: MonoMs(0),
        hub_retry_ms: HUB_ELECT_MS,
        last_peer_sync: None,
        peer_pings: Vec::new(),
        relayout_requested: false,
        idle_override: None,
        focus_override: None,
        clock_override,
        password_override: None,
        last_password_check: MonoMs(0),
        last_password_focus: false,
        sensors: None,
        frames: 0,
        fps_window_start: MonoMs(0),
        fps_window_frames: 0,
        current_fps: 0.0,
        last_debug_push: MonoMs(0),
        started: MonoMs(0),
        exit_code: None,
        profile_path: std::path::PathBuf::from("/tmp/voocat-test/profile.json"),
        reminders_path: std::path::PathBuf::from("/tmp/voocat-test/reminders.json"),
        last_save: MonoMs(0),
        mods: super::mods::Mods::empty(),
        settings: crate::settings::AppSettings::default(),
        persona: context::Persona::default(),
        brain: None,
        llm_fail: crate::llm_fail::FailureReporter::default(),
        memory_without_brain: super::brain::Memory::default(),
        worker: Some(super::worker::Worker::spawn().unwrap()),
        modal_time: Duration::ZERO,
        suspended_since: None,
        last_speech: None,
        last_behavior: None,
        dirs: AppDirs {
            home: std::path::PathBuf::from("/tmp/voocat-test"),
        },
        log_path: String::new(),
        pipe_death: None,
        pending_onboard_call: None,
        next_onboard_ping_id: 1,
        last_onboard_ui: whisker_platform::onboard::OnboardUiMode::Hidden,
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
fn the_fixture_keeps_local_time_out_of_the_minds_time_windows() {
    // 断言猫说了什么的测试都靠这一条：第一拍心思不按时间说话。它自己不跟真实钟点走，夹具改坏了在任何钟点都红。
    let (mut app, rx) = app(monitors(), Point::new(0, 0), None);
    let secs = i64::from(app.local_now().0);
    let want = 15 * 3600 + 1800;
    assert!(
        (secs - want).abs() < 60,
        "本地时刻是 {}:{:02}，该在 15:30 附近",
        secs / 3600,
        secs % 3600 / 60
    );
    let mut last_tick = None;
    app.step(&rx, &mut last_tick).unwrap();
    assert_eq!(
        app.world.speech(app.clock.mono()),
        None,
        "第一拍心思说了话，别的测试断言的气泡就被顶掉了"
    );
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
    // 调试构建渲染一帧可能超过 33ms，把 last_tick 对齐到当前时刻再测“帧间隔未到”。
    last_tick = Some(app.clock.mono());
    app.step(&rx, &mut last_tick).unwrap();
    assert_eq!(app.frames, 1);
}

#[test]
fn a_stalled_loop_rearms_the_sensors_but_a_menu_does_not_count() {
    let (mut app, _rx, script) = app_with_window(vec![]);
    // 平常的一轮不算卡。
    app.rearm_after_stall(Duration::from_millis(20));
    assert_eq!(script.rearms.get(), 0);
    // 卡了 400 毫秒，钩子重装一遍。
    app.rearm_after_stall(Duration::from_millis(400));
    assert_eq!(script.rearms.get(), 1);
    // 菜单开着 500 毫秒不算卡：模态循环里消息照常派发，钩子照常被调。
    app.modal_time = Duration::from_millis(450);
    app.rearm_after_stall(Duration::from_millis(500));
    assert_eq!(script.rearms.get(), 1);
    // 菜单之外还卡了 300 毫秒，照重装。
    app.modal_time = Duration::from_millis(200);
    app.rearm_after_stall(Duration::from_millis(500));
    assert_eq!(script.rearms.get(), 2);
    assert_eq!(app.modal_time, Duration::from_millis(200));
}

#[test]
fn resuming_from_sleep_catches_the_stats_up() {
    let (mut app, rx, script) = app_with_window(vec![]);
    // 进程像是已经跑了半小时，零时刻睡下去，现在醒来。
    // 一拍的 dt 最多算五秒，不补的话睡着的这段时间猫不会饿。
    app.clock = Clock::new().aged(MonoMs(30 * 60_000));
    let before = app.world.needs().hunger;
    app.suspended_since = Some(MonoMs(0));
    script
        .inbox
        .borrow_mut()
        .push_back(UiEvent::Lifecycle(SessionEvent::Resume));
    let mut last_tick = None;
    app.step(&rx, &mut last_tick).unwrap();
    // 睡着时饥饿每小时涨 2.5，半小时该涨 1.25 上下。
    let gained = app.world.needs().hunger - before;
    assert!(
        gained > 0.8 && gained < 2.0,
        "{gained} {:?}",
        app.world.needs()
    );
    assert!(app.suspended_since.is_none());
    // 没睡过的唤醒不补算。
    script
        .inbox
        .borrow_mut()
        .push_back(UiEvent::Lifecycle(SessionEvent::Resume));
    let after = app.world.needs().hunger;
    app.step(&rx, &mut last_tick).unwrap();
    assert!(
        app.world.needs().hunger < after + 1.0,
        "{:?}",
        app.world.needs()
    );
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
fn a_round_takes_the_signals_the_mind_has_seen() {
    // 锁屏先进内核，心思要到同一拍的现状事件里才看到它。主循环在一拍喂完之后取走的只有这一段。
    let (mut app, rx, _script) = app_with_window(vec![UiEvent::Lifecycle(SessionEvent::Lock)]);
    let mut last_tick = None;
    app.step(&rx, &mut last_tick).unwrap();
    assert!(
        app.world.take_signals().is_empty(),
        "走完一拍，心思看过的信号已经取走，不越攒越多"
    );
    app.step(&rx, &mut last_tick).unwrap();
    assert!(app.world.take_signals().is_empty());
}

#[test]
fn a_failed_round_leaves_the_seen_signals_for_the_next_one() {
    let (mut app, rx, script) = app_with_window(vec![UiEvent::Lifecycle(SessionEvent::Lock)]);
    script.fail_present.set(true);
    let mut last_tick = None;
    assert!(app.step(&rx, &mut last_tick).is_err());
    // 出错那一拍在上屏时断掉，没走到取信号那一步。信号还在内核里：心思看过，等下一拍来取，没有丢。
    let left = app.world.take_signals();
    assert!(
        matches!(
            left.as_slice(),
            [
                whisker_core::perceive::Signal::PresenceChanged { .. },
                whisker_core::perceive::Signal::Session(_)
            ]
        ),
        "{left:?}"
    );
    // 恢复后的下一拍照常：解锁的信号被心思看到，由这一拍取走。
    script.fail_present.set(false);
    script
        .inbox
        .borrow_mut()
        .push_back(UiEvent::Lifecycle(SessionEvent::Unlock));
    app.step(&rx, &mut last_tick).unwrap();
    assert!(app.world.take_signals().is_empty());
}

#[test]
fn sim_tool_is_logged_like_any_other_tool_call() {
    use crate::runtime::control::{Control, handle};
    let (mut app, _rx) = app(monitors(), Point::new(0, 0), None);
    let log = std::env::temp_dir().join(format!("voocat-sim-tool-{}.log", std::process::id()));
    let _ = std::fs::remove_file(&log);
    app.logger = Logger::to_file(LogLevel::Info, &log).unwrap();
    let mut call = |name: &str| {
        handle(
            &mut app,
            Control::SimTool {
                name: name.into(),
                args: serde_json::Value::Null,
            },
        )
    };
    assert_eq!(call("stretch")["ok"], true);
    assert_eq!(call("nope")["ok"], false);
    // 调过的那一次与大模型调用记在同一个 target 下；不认识的那次什么都没调，不留。
    let text = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(
        text.contains("\"target\":\"tool\"") && text.contains("sim-tool stretch"),
        "{text}"
    );
    assert_eq!(text.matches("sim-tool").count(), 1, "{text}");
    let _ = std::fs::remove_file(&log);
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
fn relayout_hands_every_monitor_to_the_kernel() {
    // 主屏 1920×1040 在左，副屏 2560×1400 在右。两块屏都要交给内核，
    // 地面线按窗口所在的那块算，否则猫在矮屏上游走会走到屏幕下面。
    let monitors = vec![
        Monitor {
            bounds: Rect::new(0, 0, 1920, 1080),
            work: Rect::new(0, 0, 1920, 1040),
            primary: true,
        },
        Monitor {
            bounds: Rect::new(1920, 0, 2560, 1440),
            work: Rect::new(1920, 0, 2560, 1400),
            primary: false,
        },
    ];
    let (mut app, _rx) = app(monitors, Point::new(100, 100), None);
    app.relayout().unwrap();
    assert_eq!(
        app.world.areas(),
        [Rect::new(0, 0, 1920, 1040), Rect::new(1920, 0, 2560, 1400)]
    );
    assert_eq!(app.world.area(), Rect::new(0, 0, 1920, 1040));
    assert_eq!(app.world.work(), Rect::new(0, 0, 4480, 1400));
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
fn remote_connect_triggers_fresh_monitor_relayout() {
    // 模拟在低分辨率/未稳定会话里启动后，RDP 远程连入切换为 1920×1080。
    let small = vec![Monitor {
        bounds: Rect::new(0, 0, 960, 540),
        work: Rect::new(0, 0, 960, 520),
        primary: true,
    }];
    let script = Rc::new(Script {
        inbox: RefCell::new(vec![UiEvent::Lifecycle(SessionEvent::RemoteConnect)].into()),
        ..Script::default()
    });
    let (mut app, rx) = app(
        small,
        Point::new(100, 100),
        Some(Box::new(FakeSurface(script))),
    );
    assert_eq!(app.world.work(), Rect::new(0, 0, 960, 520));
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
        health: 85.0,
        muscle: 35.0,
        personality: None,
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

/// 带共享命名锁的假平台，用来验证传感器中枢退出后的自动选举与接任。
struct SharedLockPlatform {
    held: Arc<AtomicBool>,
}

struct SharedLockGuard(Arc<AtomicBool>);

impl NamedLock for SharedLockGuard {}

impl Drop for SharedLockGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

impl Platform for SharedLockPlatform {
    fn name(&self) -> &'static str {
        "shared-lock-test"
    }
    fn monitors(&self) -> io::Result<Vec<Monitor>> {
        HeadlessPlatform.monitors()
    }
    fn cursor_pos(&self) -> io::Result<Point> {
        HeadlessPlatform.cursor_pos()
    }
    fn left_button_down(&self) -> io::Result<bool> {
        HeadlessPlatform.left_button_down()
    }
    fn session(&self) -> io::Result<whisker_platform::info::SessionInfo> {
        HeadlessPlatform.session()
    }
    fn memory(&self) -> io::Result<whisker_platform::info::MemoryInfo> {
        HeadlessPlatform.memory()
    }
    fn open_surface(&self, pos: Point, size: Point) -> io::Result<Box<dyn Surface>> {
        HeadlessPlatform.open_surface(pos, size)
    }
    fn open_control(
        &self,
        id: &str,
    ) -> io::Result<Box<dyn whisker_platform::platform::ControlListener>> {
        HeadlessPlatform.open_control(id)
    }
    fn control_request(&self, id: &str, line: &str) -> io::Result<String> {
        HeadlessPlatform.control_request(id, line)
    }
    fn local_offset_secs(&self, unix: whisker_core::time::UnixMs) -> i32 {
        HeadlessPlatform.local_offset_secs(unix)
    }
    fn foreground(&self) -> io::Result<Option<whisker_platform::info::ForegroundInfo>> {
        HeadlessPlatform.foreground()
    }
    fn focused_is_password(&self) -> io::Result<bool> {
        HeadlessPlatform.focused_is_password()
    }
    fn visible_windows(&self) -> io::Result<Vec<whisker_platform::info::RawWindow>> {
        HeadlessPlatform.visible_windows()
    }
    fn last_input_ms(&self) -> io::Result<u64> {
        HeadlessPlatform.last_input_ms()
    }
    fn boot_time(&self) -> io::Result<whisker_core::time::UnixMs> {
        HeadlessPlatform.boot_time()
    }
    fn capture_region(&self, region: Rect) -> io::Result<Frame> {
        HeadlessPlatform.capture_region(region)
    }
    fn try_lock(&self, _name: &str) -> io::Result<Option<Box<dyn NamedLock>>> {
        if self
            .held
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            Ok(Some(Box::new(SharedLockGuard(Arc::clone(&self.held)))))
        } else {
            Ok(None)
        }
    }
}

#[test]
fn hub_failover_elects_standby_instance_and_resumes_usage_logging() {
    let dir = std::env::temp_dir().join(format!("voocat-hub-failover-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let held = Arc::new(AtomicBool::new(false));
    let platform: Arc<dyn Platform> = Arc::new(SharedLockPlatform {
        held: Arc::clone(&held),
    });

    let (mut hub_a, _rx_a) = app(monitors(), Point::new(0, 0), None);
    hub_a.id = "cat-a".into();
    hub_a.dirs = AppDirs { home: dir.clone() };
    hub_a.platform = Arc::clone(&platform);
    assert!(hub_a.try_become_hub(false));
    assert!(hub_a.usage_lock.is_some());

    let (mut standby_b, rx_b) = app(monitors(), Point::new(400, 0), None);
    standby_b.id = "cat-b".into();
    standby_b.dirs = AppDirs { home: dir.clone() };
    standby_b.platform = Arc::clone(&platform);
    assert!(!standby_b.try_become_hub(false));
    assert!(standby_b.usage_lock.is_none());

    // 主实例退出并放锁，备实例过一个选举周期后自动接任中枢。
    drop(hub_a);
    assert!(!held.load(Ordering::Acquire));

    standby_b.clock = standby_b.clock.clone().aged(MonoMs(HUB_ELECT_MS + 100));
    let mut last_tick = None;
    standby_b.step(&rx_b, &mut last_tick).unwrap();
    assert!(standby_b.usage_lock.is_some(), "中枢退出后备实例应自动接任");
    assert!(standby_b.usage_log.is_some());
    assert_eq!(status::status(&standby_b)["perception"]["usage_hub"], true);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn two_instances_discover_each_other_and_peer_ping_works() {
    let dir = std::env::temp_dir().join(format!("voocat-two-cats-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    let (mut cat_a, rx_a) = app(monitors(), Point::new(100, 752), None);
    cat_a.id = "cat-a".into();
    cat_a.dirs = AppDirs { home: dir.clone() };

    let (mut cat_b, rx_b) = app(monitors(), Point::new(600, 752), None);
    cat_b.id = "cat-b".into();
    cat_b.dirs = AppDirs { home: dir.clone() };

    let mut tick_a = None;
    let mut tick_b = None;
    // cat-a 先写入心跳，cat-b 随后步进即可看到 cat-a；再推一个同步周期，cat-a 也看到 cat-b。
    cat_a.step(&rx_a, &mut tick_a).unwrap();
    cat_b.step(&rx_b, &mut tick_b).unwrap();
    assert_eq!(cat_b.world.peers().len(), 1);
    assert_eq!(cat_b.world.peers()[0].id, "cat-a");

    cat_a.clock = cat_a.clock.clone().aged(MonoMs(peers::PEER_SYNC_MS + 50));
    cat_a.step(&rx_a, &mut tick_a).unwrap();
    assert_eq!(cat_a.world.peers().len(), 1);
    assert_eq!(cat_a.world.peers()[0].id, "cat-b");
    assert_eq!(status::status(&cat_a)["peers"][0]["id"], "cat-b");

    // 通过控制管道的 peer-ping 也能直接通告同伴。
    let parsed = control::parse(r#"{"cmd":"peer-ping","id":"cat-c","x":900,"y":752}"#).unwrap();
    let reply = control::handle(&mut cat_a, parsed);
    assert_eq!(reply["ok"], true, "{reply}");
    assert_eq!(reply["peers"], 2);

    let _ = std::fs::remove_dir_all(&dir);
}

struct MockSettingsPlatform {
    autostart: AtomicBool,
    patch: std::sync::Mutex<Option<whisker_platform::settings::SettingsPatch>>,
}

impl Platform for MockSettingsPlatform {
    fn name(&self) -> &'static str {
        "mock-settings"
    }
    fn monitors(&self) -> io::Result<Vec<Monitor>> {
        HeadlessPlatform.monitors()
    }
    fn cursor_pos(&self) -> io::Result<Point> {
        HeadlessPlatform.cursor_pos()
    }
    fn session(&self) -> io::Result<whisker_platform::info::SessionInfo> {
        HeadlessPlatform.session()
    }
    fn memory(&self) -> io::Result<whisker_platform::info::MemoryInfo> {
        HeadlessPlatform.memory()
    }
    fn open_surface(&self, pos: Point, size: Point) -> io::Result<Box<dyn Surface>> {
        HeadlessPlatform.open_surface(pos, size)
    }
    fn open_control(
        &self,
        id: &str,
    ) -> io::Result<Box<dyn whisker_platform::platform::ControlListener>> {
        HeadlessPlatform.open_control(id)
    }
    fn control_request(&self, id: &str, line: &str) -> io::Result<String> {
        HeadlessPlatform.control_request(id, line)
    }
    fn local_offset_secs(&self, unix: whisker_core::time::UnixMs) -> i32 {
        HeadlessPlatform.local_offset_secs(unix)
    }
    fn capture_region(&self, region: Rect) -> io::Result<Frame> {
        HeadlessPlatform.capture_region(region)
    }
    fn left_button_down(&self) -> io::Result<bool> {
        HeadlessPlatform.left_button_down()
    }
    fn foreground(&self) -> io::Result<Option<whisker_platform::info::ForegroundInfo>> {
        HeadlessPlatform.foreground()
    }
    fn focused_is_password(&self) -> io::Result<bool> {
        HeadlessPlatform.focused_is_password()
    }
    fn visible_windows(&self) -> io::Result<Vec<whisker_platform::info::RawWindow>> {
        HeadlessPlatform.visible_windows()
    }
    fn last_input_ms(&self) -> io::Result<u64> {
        HeadlessPlatform.last_input_ms()
    }
    fn boot_time(&self) -> io::Result<whisker_core::time::UnixMs> {
        HeadlessPlatform.boot_time()
    }
    fn try_lock(&self, name: &str) -> io::Result<Option<Box<dyn NamedLock>>> {
        HeadlessPlatform.try_lock(name)
    }
    fn autostart_status(&self) -> io::Result<bool> {
        Ok(self.autostart.load(Ordering::Relaxed))
    }
    fn set_autostart(&self, enabled: bool) -> io::Result<()> {
        self.autostart.store(enabled, Ordering::Relaxed);
        Ok(())
    }
    fn open_settings_dialog(
        &self,
        _view: &whisker_platform::settings::SettingsView,
    ) -> io::Result<Option<whisker_platform::settings::SettingsPatch>> {
        Ok(self.patch.lock().unwrap().take())
    }
}

#[test]
fn tray_menu_quit_exits_and_settings_dialog_applies_patch() {
    let dir = std::env::temp_dir().join(format!("voocat-r8-runtime-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let dirs = AppDirs { home: dir.clone() };
    dirs.ensure().unwrap();

    // 1. 托盘菜单选“退出 VooCat”（下标 3）应干净退出。
    let (mut app_quit, rx_quit, script_quit) = app_with_window(vec![UiEvent::TrayMenu]);
    script_quit.menu_choice.set(Some(3));
    let mut tick = None;
    app_quit.step(&rx_quit, &mut tick).unwrap();
    assert_eq!(app_quit.exit_code, Some(0));
    assert_eq!(script_quit.menus.get(), 1);

    // 2. 设置面板保存后应更新音量、静音、开机自启、提醒表与大模型配置。
    let patch = whisker_platform::settings::SettingsPatch {
        llm_enabled: false,
        llm_provider: "glm".into(),
        llm_model: String::new(),
        llm_base_url: String::new(),
        llm_api_key: None,
        volume: 42,
        muted: true,
        autostart: true,
        add_reminders: vec![whisker_platform::settings::NewReminder {
            text: "站起来走走".into(),
            every_minutes: 30,
            from: None,
            to: None,
        }],
        remove_reminder_ids: vec![],
        start_new_instance: false,
        stop_instance_ids: vec![],
    };
    let platform = Arc::new(MockSettingsPlatform {
        autostart: AtomicBool::new(false),
        patch: std::sync::Mutex::new(Some(patch)),
    });
    let (mut app_cfg, rx_cfg, _script_cfg) = app_with_window(vec![UiEvent::OpenSettings]);
    app_cfg.dirs = dirs.clone();
    app_cfg.reminders_path = dirs.config_dir().join("reminders.json");
    app_cfg.platform = platform.clone();
    let mut tick2 = None;
    app_cfg.step(&rx_cfg, &mut tick2).unwrap();

    assert_eq!(app_cfg.settings.volume, 42);
    assert!(app_cfg.settings.muted);
    assert_eq!(status::status(&app_cfg)["settings"]["volume"], 42);
    assert_eq!(status::status(&app_cfg)["settings"]["effective_volume"], 0);
    assert!(platform.autostart_status().unwrap());
    assert_eq!(
        crate::reminders::load(&app_cfg.reminders_path)
            .unwrap()
            .len(),
        1
    );

    // 3. 控制管道 reload-settings 能重读磁盘上的最新音量。
    crate::settings::save(
        &dirs,
        &crate::settings::AppSettings {
            volume: 65,
            muted: false,
        },
    )
    .unwrap();
    let parsed = control::parse(r#"{"cmd":"reload-settings"}"#).unwrap();
    let reply = control::handle(&mut app_cfg, parsed);
    assert_eq!(reply["ok"], true, "{reply}");
    assert_eq!(reply["volume"], 65);
    assert_eq!(app_cfg.settings.effective_volume(), 65);

    let _ = std::fs::remove_dir_all(&dir);
}
