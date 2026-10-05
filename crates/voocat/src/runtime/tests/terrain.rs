//! 运行时窗口地形与跳跃感知测试：双速事件顺序、密码框抢占、快通道降级、`terrain_recheck` 与单调时钟同步。

use std::{
    collections::HashMap,
    io,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
    },
    time::Duration,
};

use whisker_core::{
    behavior::Behavior,
    effect::Effect,
    event::Event,
    geom::{Point, Rect},
    terrain::{FAST_POLL_MS, SurfaceId, TrackedWindow, foot_to_win},
    time::{Clock, MonoMs, local_parts},
};
use whisker_platform::{
    headless::HeadlessPlatform,
    info::{ForegroundInfo, MemoryInfo, Monitor, RawWindow, SessionInfo},
    platform::{ControlListener, NamedLock, Platform},
    surface::Surface,
};

use super::{app, monitors};

#[derive(Default)]
pub(super) struct MockTerrainState {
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

pub(super) struct MockTerrainPlatform {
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

pub(super) fn make_raw_window(id: u64, pid: u32, rect: Rect) -> RawWindow {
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
pub(super) fn place_cat_on_window(app: &mut super::App, win: Rect, mono: MonoMs) {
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

fn morning_offset(clock: &Clock) -> i32 {
    let (_, now) = local_parts(clock.unix(), 0);
    let want = 8 * 3600 + 1800;
    ((want as i64 - i64::from(now.0)).rem_euclid(86_400)) as i32
}

#[test]
fn observe_orders_password_tracked_focus_windows_before_observe() {
    let (mut app, _rx) = app(monitors(), Point::new(400, 0), None);
    let (platform, state) = MockTerrainPlatform::new();
    let win_rect = Rect::new(300, 600, 500, 300);
    {
        let mut s = state.lock().unwrap();
        s.raw_windows = vec![make_raw_window(101, 77, win_rect)];
        s.foreground = Some(ForegroundInfo {
            exe_path: "notepad.exe".into(),
            title: "note".into(),
            pid: 77,
            rect: Some(win_rect),
        });
        s.tracked_result = Some(Ok(Some(TrackedWindow {
            id: 101,
            pid: 77,
            rect: win_rect,
            visible: true,
            minimized: false,
            cloaked: false,
        })));
        s.password_focused = false;
    }
    app.platform = platform;
    app.focus_dirty = true;
    let mut init = Vec::new();
    app.observe(&mut init, MonoMs(1000));
    for ev in init {
        let _ = app.world.handle(ev);
    }
    place_cat_on_window(&mut app, win_rect, MonoMs(1016));
    assert_eq!(app.world.tracked_window(), Some(101));

    // 即使刚查过密码框不久，只要 focus_dirty 为真，仍应触发 PasswordFocus 且排在其余感知事件之前。
    state.lock().unwrap().password_focused = true;
    app.clock_override = Some((morning_offset(&app.clock), MonoMs(u64::MAX)));
    app.last_password_check = MonoMs(5000);
    app.last_password_focus = false;
    app.last_fast_poll = None;
    app.focus_dirty = true;
    let mut events = Vec::new();
    app.observe(&mut events, MonoMs(5050));

    let pwd_idx = events
        .iter()
        .position(|e| matches!(e, Event::PasswordFocus { focused: true, .. }))
        .expect("was_focus_dirty should trigger PasswordFocus");
    let tracked_idx = events
        .iter()
        .position(|e| matches!(e, Event::WindowTracked { id: 101, .. }))
        .expect("missing WindowTracked");
    let focus_idx = events
        .iter()
        .position(|e| matches!(e, Event::Focus { .. }))
        .expect("missing Focus");
    let windows_idx = events
        .iter()
        .position(|e| matches!(e, Event::Windows(_)))
        .expect("missing Windows");
    let observe_idx = events
        .iter()
        .position(|e| matches!(e, Event::Observe { .. }))
        .expect("missing Observe");

    assert!(pwd_idx < tracked_idx, "{events:?}");
    assert!(tracked_idx < observe_idx, "{events:?}");
    assert!(focus_idx < observe_idx, "{events:?}");
    assert!(windows_idx < observe_idx, "{events:?}");

    // 顺序喂入世界后，Observe 看到 password_focus == true 且同拍不触发 Speak。
    let mut pwd_before_observe = false;
    let mut speaks = 0usize;
    for ev in events {
        if matches!(ev, Event::Observe { .. }) {
            pwd_before_observe = app.world.perception().password_focus;
        }
        speaks += app
            .world
            .handle(ev)
            .into_iter()
            .filter(|fx| matches!(fx, Effect::Speak { .. }))
            .count();
    }
    assert!(pwd_before_observe);
    assert_eq!(speaks, 0);
}

#[test]
fn fast_poll_respects_interval_switches_target_immediately_and_skips_when_idle() {
    let (mut app, _rx) = app(monitors(), Point::new(400, 752), None);
    let (platform, state) = MockTerrainPlatform::new();
    let win_a = Rect::new(200, 760, 300, 240);
    let win_b = Rect::new(560, 760, 300, 240);
    {
        let mut s = state.lock().unwrap();
        s.raw_windows = vec![
            make_raw_window(101, 77, win_a),
            make_raw_window(102, 88, win_b),
        ];
        s.tracked_by_id.insert(
            102,
            Ok(Some(TrackedWindow {
                id: 102,
                pid: 88,
                rect: win_b,
                visible: true,
                minimized: false,
                cloaked: false,
            })),
        );
    }
    app.platform = platform;

    // 站在地面时 tracked_window 为 None，不应调用 window_rect。
    app.focus_dirty = true;
    let mut init = Vec::new();
    app.observe(&mut init, MonoMs(100));
    for ev in init {
        let _ = app.world.handle(ev);
    }
    assert_eq!(
        state
            .lock()
            .unwrap()
            .window_rect_calls
            .load(Ordering::Relaxed),
        0
    );

    place_cat_on_window(&mut app, win_a, MonoMs(120));
    assert_eq!(app.world.tracked_window(), Some(101));

    // 快通道出错：告警一次、不发 WindowTracked、喂入后仍保持原支撑。
    state
        .lock()
        .unwrap()
        .tracked_by_id
        .insert(101, Err(io::ErrorKind::PermissionDenied));
    let mut ev1 = Vec::new();
    app.observe(&mut ev1, MonoMs(1000));
    assert!(app.tracked_warned);
    assert!(!ev1.iter().any(|e| matches!(e, Event::WindowTracked { .. })));
    for ev in ev1 {
        let _ = app.world.handle(ev);
    }
    assert_eq!(
        app.world.support(),
        Some(SurfaceId::WindowTop { id: 101, pid: 77 })
    );
    assert_ne!(app.world.behavior(), Behavior::Drop);

    // 未达 100ms 间隔或单调时钟倒退时不重复轮询。
    let calls_after_first = state
        .lock()
        .unwrap()
        .window_rect_calls
        .load(Ordering::Relaxed);
    let mut ev_early = Vec::new();
    app.observe(&mut ev_early, MonoMs(1000 + FAST_POLL_MS - 1));
    app.observe(&mut ev_early, MonoMs(950));
    assert_eq!(
        state
            .lock()
            .unwrap()
            .window_rect_calls
            .load(Ordering::Relaxed),
        calls_after_first
    );

    // 恢复 Ok 后清除 tracked_warned 并推送 WindowTracked。
    state.lock().unwrap().tracked_by_id.insert(
        101,
        Ok(Some(TrackedWindow {
            id: 101,
            pid: 77,
            rect: win_a,
            visible: true,
            minimized: false,
            cloaked: false,
        })),
    );
    let mut t = 1000 + FAST_POLL_MS;
    let mut ev2 = Vec::new();
    app.observe(&mut ev2, MonoMs(t));
    assert!(!app.tracked_warned);
    assert!(
        ev2.iter()
            .any(|e| matches!(e, Event::WindowTracked { id: 101, .. }))
    );

    // 跳跃从 101 切换到 102（Anticipation -> Flight）：间隔不足 100ms 也应立即轮询 102。
    assert!(app.world.request_jump(Some(102), MonoMs(t)).is_ok());
    let mut prev_poll_101 = MonoMs(t);
    for _ in 0..400 {
        t += 16;
        let _ = app.world.handle(Event::Tick { now: MonoMs(t) });
        if app.world.tracked_window() == Some(102) {
            break;
        }
        let mut step_ev = Vec::new();
        app.observe(&mut step_ev, MonoMs(t));
        if let Some((101, m)) = app.last_fast_poll {
            prev_poll_101 = m;
        }
    }
    assert_eq!(
        app.world.tracked_window(),
        Some(102),
        "behavior={:?}",
        app.world.behavior()
    );
    assert!(t.saturating_sub(prev_poll_101.0) < FAST_POLL_MS);
    let before_switch = state
        .lock()
        .unwrap()
        .window_rect_calls
        .load(Ordering::Relaxed);
    let mut ev_sw = Vec::new();
    app.observe(&mut ev_sw, MonoMs(t));
    assert_eq!(
        state
            .lock()
            .unwrap()
            .window_rect_calls
            .load(Ordering::Relaxed),
        before_switch + 1
    );
    assert_eq!(
        state
            .lock()
            .unwrap()
            .last_window_rect_id
            .load(Ordering::Relaxed),
        102
    );
    assert!(
        ev_sw
            .iter()
            .any(|e| matches!(e, Event::WindowTracked { id: 102, .. }))
    );

    // 关闭 window_terrain 后不再调用 window_rect。
    app.settings.window_terrain = false;
    app.world.set_window_terrain(false);
    let calls_disabled = state
        .lock()
        .unwrap()
        .window_rect_calls
        .load(Ordering::Relaxed);
    let mut ev_off = Vec::new();
    app.observe(&mut ev_off, MonoMs(t + 500));
    assert_eq!(
        state
            .lock()
            .unwrap()
            .window_rect_calls
            .load(Ordering::Relaxed),
        calls_disabled
    );
}

#[test]
fn terrain_recheck_triggers_slow_snapshot_without_polling_focus_or_password() {
    let (mut app, _rx) = app(monitors(), Point::new(400, 0), None);
    let (platform, state) = MockTerrainPlatform::new();
    let lower = Rect::new(200, 600, 600, 300);
    let upper = Rect::new(500, 500, 400, 400);
    state.lock().unwrap().raw_windows = vec![
        make_raw_window(200, 2, upper),
        make_raw_window(101, 1, lower),
    ];
    app.platform = platform;
    app.focus_dirty = true;
    let mut init = Vec::new();
    app.observe(&mut init, MonoMs(100));
    for ev in init {
        let _ = app.world.handle(ev);
    }
    place_cat_on_window(&mut app, Rect::new(200, 600, 300, 300), MonoMs(120));
    assert_eq!(app.world.tracked_window(), Some(101));

    // 快通道上报下层窗水平微移（仍有上层遮挡窗），触发 terrain_recheck。
    let _ = app.world.handle(Event::WindowTracked {
        id: 101,
        state: Some(TrackedWindow {
            id: 101,
            pid: 1,
            rect: Rect::new(210, 600, 600, 300),
            visible: true,
            minimized: false,
            cloaked: false,
        }),
        now: MonoMs(700),
    });

    app.focus_dirty = false;
    app.last_snapshot = MonoMs(1000);
    app.last_password_check = MonoMs(1090);
    let (before_vis, before_pwd, before_fg) = {
        let s = state.lock().unwrap();
        (
            s.visible_calls.load(Ordering::Relaxed),
            s.password_calls.load(Ordering::Relaxed),
            s.foreground_calls.load(Ordering::Relaxed),
        )
    };
    let mut ev = Vec::new();
    app.observe(&mut ev, MonoMs(1100));
    let s = state.lock().unwrap();
    assert!(s.visible_calls.load(Ordering::Relaxed) > before_vis);
    assert_eq!(s.password_calls.load(Ordering::Relaxed), before_pwd);
    assert_eq!(s.foreground_calls.load(Ordering::Relaxed), before_fg);
    assert!(ev.iter().any(|e| matches!(e, Event::Windows(_))));
}

#[test]
fn note_mono_syncs_clock_for_observe_and_sim_windows() {
    let (mut app1, _rx1) = app(monitors(), Point::new(400, 752), None);
    let (platform, state) = MockTerrainPlatform::new();
    state.lock().unwrap().raw_windows = vec![make_raw_window(42, 7, Rect::new(300, 700, 400, 200))];
    app1.platform = platform;
    app1.focus_dirty = true;
    let mut ev = Vec::new();
    app1.observe(&mut ev, MonoMs(5000));
    for e in ev {
        let _ = app1.world.handle(e);
    }
    let p42 = app1
        .world
        .terrain()
        .find_platform(SurfaceId::WindowTop { id: 42, pid: 7 }, 500)
        .expect("win 42 platform");
    assert_eq!(p42.stable_since, MonoMs(5000));
    assert!(!app1.world.terrain().is_stable(&p42, MonoMs(5000)));

    let (mut app2, _rx2) = app(monitors(), Point::new(400, 752), None);
    std::thread::sleep(Duration::from_millis(25));
    let before = app2.clock.mono();
    let cmd = crate::runtime::control::parse(
        r#"{"cmd":"sim-windows","windows":[{"id":43,"pid":8,"x":300,"y":700,"w":400,"h":200}]}"#,
    )
    .unwrap();
    let reply = crate::runtime::control::handle(&mut app2, cmd);
    let after = app2.clock.mono();
    assert_eq!(reply["ok"], true, "{reply}");
    let p43 = app2
        .world
        .terrain()
        .find_platform(SurfaceId::WindowTop { id: 43, pid: 8 }, 500)
        .expect("win 43 platform");
    assert!(p43.stable_since >= before && p43.stable_since <= after);
    assert!(p43.stable_since.0 > 0);
}

#[test]
fn on_body_is_click_through_on_shadow_occluder_and_clickable_outside() {
    use whisker_core::{
        behavior::{OccluderStyle, WindowPassMode},
        perceive::WindowInfo,
        terrain::{half_win_w, padded_blocker_x},
        world::DebugPatch,
    };
    let (mut app, _rx) = app(monitors(), Point::new(400, 752), None);
    let tall = Rect::new(600, 100, 320, 920);
    let (pad_l, _) = padded_blocker_x(tall, app.scale);
    let hw = half_win_w(&app.world.rect());
    let _ = app.world.handle(Event::Windows(vec![WindowInfo {
        id: 55,
        pid: 9,
        rect: tall,
        title: "tall".into(),
        app: "notepad.exe".into(),
        category: whisker_core::apps::Category::Other,
        minimized: false,
        fullscreen: false,
    }]));
    let mut ov = app.world.debug_overrides();
    ov.window_pass_mode = WindowPassMode::BehindShadow;
    let _ = app.world.apply_debug_patch(DebugPatch {
        needs: app.world.needs(),
        personality: app.world.personality(),
        pos: Some(Point::new(pad_l - hw - 8, 752)),
        overrides: ov,
    });
    let mut t = 100u64;
    let _ = app.world.handle(Event::Tick { now: MonoMs(t) });
    assert!(app.world.request_walk(1, MonoMs(t)).is_ok());
    let mut matched = false;
    for _ in 0..80 {
        t += 16;
        let _ = app.world.handle(Event::Tick { now: MonoMs(t) });
        let Some(occ) = app.world.window_occluder() else {
            continue;
        };
        if occ.style != OccluderStyle::Shadow {
            continue;
        }
        let rig = app.world.rig_pose(MonoMs(t));
        app.frame = crate::runtime::helpers::render_rig(&app, &rig).unwrap();
        let (mut inside_pt, mut outside_pt) = (None, None);
        for y in 0..app.frame.height as i32 {
            for x in 0..app.frame.width as i32 {
                if !app.frame.is_opaque_at(x, y) {
                    continue;
                }
                let sp = Point::new(app.world.pos.x + x, app.world.pos.y + y);
                if occ.rect.contains(sp) && inside_pt.is_none() {
                    inside_pt = Some(sp);
                } else if !occ.rect.contains(sp) && outside_pt.is_none() {
                    outside_pt = Some(sp);
                }
            }
        }
        if let (Some(in_p), Some(out_p)) = (inside_pt, outside_pt) {
            assert!(!app.on_body(in_p), "窗后淡影像素应保持点击穿透：{in_p:?}");
            assert!(app.on_body(out_p), "露出窗口外的像素应仍可点击：{out_p:?}");
            matched = true;
            break;
        }
    }
    assert!(
        matched,
        "未能在窗后阴影穿行中同时找到遮挡内与遮挡外不透明像素"
    );
}
