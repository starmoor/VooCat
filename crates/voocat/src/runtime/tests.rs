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
mod brain_rewrite;
mod builtin;
mod debug_cli;
mod default_lines;
mod flavor;
mod llm_fail;
mod loop_and_display;
mod mod_tools;
mod mods;
mod onboard;
mod peers;
mod poke;
mod reminders;
mod settings_dialog;
mod settings_mods;
mod terrain;
mod terrain_control;
mod terrain_recheck;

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
        bubble_actions: Vec::new(),
        standalone_bubble: StandaloneBubbleState::default(),
        logger: Logger::stderr(LogLevel::Error),
        clock,
        monitors,
        monitor: 0,
        drag_anchor: None,
        drag_active: false,
        poke_times: VecDeque::new(),
        cursor_warned: false,
        idle_warned: false,
        snapshot_warned: false,
        tracked_warned: false,
        peer_warned: false,
        cursor_override: None,
        focus_dirty: false,
        last_snapshot: MonoMs(0),
        last_fast_poll: None,
        last_extra_fast_poll: Vec::new(),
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
        windows_override: None,
        pending_real_snapshot: false,
        password_override: None,
        last_password_check: MonoMs(0),
        last_password_focus: false,
        sensors: None,
        frames: 0,
        fps_window_start: MonoMs(0),
        fps_window_frames: 0,
        current_fps: 0.0,
        last_debug_push: MonoMs(0),
        debug_terrain_cache: None,
        bio_debug: driver::BioDebugRuntime::default(),
        debug_feedback: None,
        debug_feedback_seq: 0,
        debug_log: std::collections::VecDeque::new(),
        debug_log_seq: 0,
        debug_log_text: String::new(),
        pending_drag_release: None,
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
        pending_sticky_notes: None,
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
        pending_onboard_models_id: None,
        next_onboard_models_id: 1,
        onboard_models: whisker_platform::onboard::OnboardModelsState::default(),
        active_reminder: None,
        pending_reminders: std::collections::VecDeque::new(),
        last_onboard_ui: whisker_platform::onboard::OnboardUiMode::Hidden,
        update_quit: Arc::new(AtomicBool::new(false)),
        startup_update_rx: None,
        christmas: menu::christmas::ChristmasEggState::default(),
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
