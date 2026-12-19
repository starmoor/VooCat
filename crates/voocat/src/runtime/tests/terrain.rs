//! 运行时窗口地形与跳跃感知测试：双速事件顺序、密码框抢占与快通道降级（复查与穿透见 `terrain_recheck`）。

use whisker_core::{
    effect::Effect,
    event::Event,
    geom::{Point, Rect},
    terrain::TrackedWindow,
    time::{Clock, MonoMs, local_parts},
};
use whisker_platform::info::ForegroundInfo;

use super::{app, monitors};

mod fast_poll;
mod mock;
pub(super) use mock::{MockTerrainPlatform, make_raw_window, place_cat_on_window};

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
