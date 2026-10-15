//! 运行时窗口地形复查与命中测试：`terrain_recheck`、单调时钟同步与窗后阴影点击穿透。

use std::{sync::atomic::Ordering, time::Duration};

use whisker_core::{
    event::Event,
    geom::{Point, Rect},
    terrain::{SurfaceId, TrackedWindow},
    time::MonoMs,
};

use super::{
    app, monitors,
    terrain::{MockTerrainPlatform, make_raw_window, place_cat_on_window},
};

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
        age_months: f32::NAN,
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
