//! 窗口地形与跳跃感知测试共用的模拟平台、窗体构造与拖拽落窗辅助。

use std::{
    collections::HashMap,
    io,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
    },
};

use whisker_core::{
    event::Event,
    geom::{Point, Rect},
    terrain::{TrackedWindow, foot_to_win},
    time::MonoMs,
};
use whisker_platform::{
    headless::HeadlessPlatform,
    info::{ForegroundInfo, MemoryInfo, Monitor, RawWindow, SessionInfo},
    platform::{ControlListener, NamedLock, Platform},
    surface::Surface,
};

#[derive(Default)]
pub(in crate::runtime::tests) struct MockTerrainState {
    pub raw_windows: Vec<RawWindow>,
    pub tracked_result: Option<Result<Option<TrackedWindow>, io::ErrorKind>>,
    pub tracked_by_id: HashMap<u64, Result<Option<TrackedWindow>, io::ErrorKind>>,
    pub foreground: Option<ForegroundInfo>,
    pub password_focused: bool,
    pub window_rect_calls: AtomicUsize,
    pub last_window_rect_id: AtomicU64,
    pub foreground_calls: AtomicUsize,
    pub password_calls: AtomicUsize,
    pub visible_calls: AtomicUsize,
    pub fail_visible: AtomicBool,
}

pub(in crate::runtime::tests) struct MockTerrainPlatform {
    state: Arc<Mutex<MockTerrainState>>,
}

impl MockTerrainPlatform {
    pub fn new() -> (Arc<Self>, Arc<Mutex<MockTerrainState>>) {
        let state = Arc::new(Mutex::new(MockTerrainState::default()));
        (
            Arc::new(Self {
                state: Arc::clone(&state),
            }),
            state,
        )
    }
}

impl Platform for MockTerrainPlatform {
    fn name(&self) -> &'static str {
        "mock-terrain"
    }
    fn monitors(&self) -> io::Result<Vec<Monitor>> {
        HeadlessPlatform.monitors()
    }
    fn cursor_pos(&self) -> io::Result<Point> {
        HeadlessPlatform.cursor_pos()
    }
    fn session(&self) -> io::Result<SessionInfo> {
        HeadlessPlatform.session()
    }
    fn memory(&self) -> io::Result<MemoryInfo> {
        HeadlessPlatform.memory()
    }
    fn open_surface(&self, pos: Point, size: Point) -> io::Result<Box<dyn Surface>> {
        HeadlessPlatform.open_surface(pos, size)
    }
    fn open_control(&self, id: &str) -> io::Result<Box<dyn ControlListener>> {
        HeadlessPlatform.open_control(id)
    }
    fn control_request(&self, id: &str, line: &str) -> io::Result<String> {
        HeadlessPlatform.control_request(id, line)
    }
    fn local_offset_secs(&self, unix: whisker_core::time::UnixMs) -> i32 {
        HeadlessPlatform.local_offset_secs(unix)
    }
    fn capture_region(&self, region: Rect) -> io::Result<whisker_render::frame::Frame> {
        HeadlessPlatform.capture_region(region)
    }
    fn left_button_down(&self) -> io::Result<bool> {
        HeadlessPlatform.left_button_down()
    }
    fn foreground(&self) -> io::Result<Option<ForegroundInfo>> {
        let s = self.state.lock().unwrap();
        s.foreground_calls.fetch_add(1, Ordering::Relaxed);
        Ok(s.foreground.clone())
    }
    fn focused_is_password(&self) -> io::Result<bool> {
        let s = self.state.lock().unwrap();
        s.password_calls.fetch_add(1, Ordering::Relaxed);
        Ok(s.password_focused)
    }
    fn visible_windows(&self) -> io::Result<Vec<RawWindow>> {
        let s = self.state.lock().unwrap();
        s.visible_calls.fetch_add(1, Ordering::Relaxed);
        if s.fail_visible.load(Ordering::Relaxed) {
            return Err(io::Error::other("boom"));
        }
        Ok(s.raw_windows.clone())
    }
    fn window_rect(&self, id: u64) -> io::Result<Option<TrackedWindow>> {
        let s = self.state.lock().unwrap();
        s.window_rect_calls.fetch_add(1, Ordering::Relaxed);
        s.last_window_rect_id.store(id, Ordering::Relaxed);
        match s.tracked_by_id.get(&id).copied().or(s.tracked_result) {
            None => Ok(None),
            Some(Ok(v)) => Ok(v),
            Some(Err(kind)) => Err(io::Error::new(kind, "window_rect failed")),
        }
    }
    fn last_input_ms(&self) -> io::Result<u64> {
        Ok(0)
    }
    fn boot_time(&self) -> io::Result<whisker_core::time::UnixMs> {
        HeadlessPlatform.boot_time()
    }
    fn try_lock(&self, name: &str) -> io::Result<Option<Box<dyn NamedLock>>> {
        HeadlessPlatform.try_lock(name)
    }
}

pub(in crate::runtime::tests) fn make_raw_window(id: u64, pid: u32, rect: Rect) -> RawWindow {
    RawWindow {
        id,
        pid,
        rect,
        title: format!("win-{id}"),
        exe_path: "notepad.exe".into(),
        minimized: false,
    }
}

/// 把猫通过拖拽松手放到指定窗顶，确保 `support` 绑定到该窗口。
pub(in crate::runtime::tests) fn place_cat_on_window(
    app: &mut crate::runtime::App,
    win: Rect,
    mono: MonoMs,
) {
    let win_size = app.world.rect();
    let target_foot = Point::new(win.x + win.w / 2, win.y);
    let target_pos = foot_to_win(target_foot, &win_size, app.scale);
    let _ = app.world.handle(Event::Observe {
        now: app.clock.unix(),
        mono,
        idle_ms: 0,
        offset_secs: 0,
    });
    let _ = app.world.handle(Event::DragStart { pos: app.world.pos });
    let _ = app.world.handle(Event::DragDelta {
        dx: target_pos.x - app.world.pos.x,
        dy: target_pos.y - app.world.pos.y,
    });
    let _ = app.world.handle(Event::DragEnd);
    for dt in [16, 200, 400] {
        let _ = app.world.handle(Event::Tick {
            now: MonoMs(mono.0 + dt),
        });
    }
}
