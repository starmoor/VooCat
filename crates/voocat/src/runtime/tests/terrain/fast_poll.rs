//! 快通道窗口矩形轮询节流、目标切换即时轮询与禁用跳过回归测试。

use std::{io, sync::atomic::Ordering};

use whisker_core::{
    behavior::Behavior,
    event::Event,
    geom::{Point, Rect},
    terrain::{FAST_POLL_MS, SurfaceId, TrackedWindow},
    time::MonoMs,
};

use super::{MockTerrainPlatform, app, make_raw_window, monitors, place_cat_on_window};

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
