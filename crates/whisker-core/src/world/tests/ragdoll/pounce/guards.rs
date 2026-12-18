//! 扑跃目标朝向、边缘零速阻挡、极端输入与超时收尾边界守卫回归测试。

use super::*;

#[test]
fn pounce_target_delta_zero_and_no_cursor_match_facing() {
    let start_x = 900;
    let head_x = start_x + crate::pose::HEAD_CENTER.0 as i32;
    for (idx, (init_left, cursor_x, expect_left)) in [
        (false, Some(start_x - 180), true),
        (true, Some(start_x + 320), false),
        (false, Some(head_x), false),
        (true, Some(head_x), true),
        (false, None, false),
        (true, None, true),
    ]
    .into_iter()
    .enumerate()
    {
        let mut w = floor_world(start_x, 30 + idx as u64);
        if let Some(cx) = cursor_x {
            set_cursor(&mut w, cx, TEST_FLOOR_Y + 40);
        }
        (w.behavior.facing_left, _) = (init_left, w.anim.face(init_left));
        perform_pounce(&mut w, 16);
        let p = pounce_state(&w);
        assert_pounce_finite(&p);
        assert_eq!(w.behavior.facing_left, expect_left, "case {idx}");
        assert!(
            if expect_left { p.vx < 0.0 } else { p.vx > 0.0 },
            "case {idx}"
        );
        let end = tick_pounce_done(&mut w, 16);
        assert_eq!((w.behavior(), w.pos.y), (Behavior::Idle, TEST_FLOOR_Y));
        assert_eq!(w.behavior.last_embarrassed_at, Some(MonoMs(end)));
        assert!(if expect_left {
            w.pos.x < start_x - 50
        } else {
            w.pos.x > start_x + 50
        });
    }
}

#[test]
fn pounce_flush_edges_and_left_blocker_zero_velocity() {
    use super::super::super::terrain_jump::make_win;

    for (start_x, facing_left, cursor_x, seed) in
        [(0, true, -300, 41), (TEST_MAX_X, false, 2220, 42)]
    {
        let mut w = floor_world(start_x, seed);
        set_cursor(&mut w, cursor_x, TEST_FLOOR_Y + 40);
        perform_pounce(&mut w, 16);
        let p0 = pounce_state(&w);
        assert_pounce_finite(&p0);
        assert_eq!(
            (w.behavior.facing_left, p0.vx, p0.x),
            (facing_left, 0.0, start_x as f32)
        );
        assert!(!p0.vx.is_sign_negative(), "零水平速度不应为 -0.0");
    }

    // Flight 途中高速撞击左缘：尚未落地前水平速度即归零且不越界。
    let mut w_left = floor_world(10, 43);
    set_cursor(&mut w_left, -400, TEST_FLOOR_Y + 40);
    perform_pounce(&mut w_left, 16);
    if let crate::behavior::ActionPayload::Pounce(ref mut p) = w_left.behavior.runner.active.payload
    {
        p.vx = -600.0;
    }
    let (mut now, mut saw_zeroed) = (16u64, false);
    for _ in 0..80 {
        now += 16;
        w_left.handle(Event::Tick { now: MonoMs(now) });
        assert!(w_left.pos.x >= 0 && w_left.pos.x <= TEST_MAX_X);
        if w_left.behavior.is_pounce_in_flight() {
            let p = pounce_state(&w_left);
            assert_pounce_finite(&p);
            if p.x <= 0.0 {
                assert_eq!(p.vx, 0.0, "Flight 贴左缘后 vx 必须归零");
                saw_zeroed = true;
            }
        }
    }
    assert!(saw_zeroed && w_left.pos.y == TEST_FLOOR_Y);

    let blocker = Rect::new(400, TEST_FLOOR_Y, 260, 288);
    let mut w_blk = World::new(Point::new(620, TEST_FLOOR_Y), TEST_SIZE, TEST_WORK, 44);
    w_blk.handle(Event::Windows(vec![make_win(88, 88, blocker)]));
    w_blk.handle(Event::Tick { now: MonoMs(0) });
    set_cursor(&mut w_blk, 300, TEST_FLOOR_Y + 40);
    perform_pounce(&mut w_blk, 16);
    let pb = pounce_state(&w_blk);
    assert_pounce_finite(&pb);
    assert!(w_blk.behavior.facing_left && pb.vx <= 0.0);
    for step in 1..=80u64 {
        w_blk.handle(Event::Tick {
            now: MonoMs(16 + step * 16),
        });
        assert!(w_blk.pos.x + TEST_SIZE.x / 2 >= blocker.right());
    }
}

#[test]
fn pounce_narrow_window_top_extreme_inputs_and_shrunk_work_stay_safe() {
    use crate::behavior::{ActionPayload, state::PouncePhase, state::PounceState};

    // 最小有效窗宽 96（2*FOOT_HALF_W + MIN_WALK_SPAN）；起点偏出右缘时朝右扑跃不得反向漂移。
    let (mut w_narrow, t0) = spawn_on_window_top(Rect::new(800, 660, 96, 260), 51);
    let plat = *w_narrow
        .terrain
        .platforms()
        .iter()
        .find(|p| !p.id.is_work_floor())
        .unwrap();
    let (safe_min, safe_max) = (plat.safe_l - TEST_SIZE.x / 2, plat.safe_r - TEST_SIZE.x / 2);
    w_narrow.pos.x = safe_max + 12;
    (w_narrow.behavior.facing_left, _) = (false, w_narrow.anim.face(false));
    set_cursor(&mut w_narrow, 1920, 600);
    perform_pounce(&mut w_narrow, t0 + 16);
    let pn = pounce_state(&w_narrow);
    assert_pounce_finite(&pn);
    assert!(!w_narrow.behavior.facing_left && pn.vx >= 0.0);
    assert!(pn.min_x >= safe_min && pn.max_x <= safe_max && pn.x <= safe_max as f32);

    for (scale, cursor_x, seed) in [
        (f32::NAN, i32::MAX, 52),
        (f32::INFINITY, i32::MIN, 53),
        (-2.0, i32::MAX, 54),
        (0.0, i32::MIN, 55),
    ] {
        let mut w = floor_world(800, seed);
        w.scale = scale;
        set_cursor(&mut w, cursor_x, 100);
        perform_pounce(&mut w, 16);
        let p = pounce_state(&w);
        assert_pounce_finite(&p);
        assert_eq!(w.behavior.facing_left, cursor_x == i32::MIN);
        assert!(if cursor_x == i32::MAX {
            p.vx >= 0.0
        } else {
            p.vx <= 0.0
        });
    }

    let mut w_bad = floor_world(1400, 56);
    perform_pounce(&mut w_bad, 16);
    if let ActionPayload::Pounce(ref mut p) = w_bad.behavior.runner.active.payload {
        *p = PounceState {
            phase: PouncePhase::Flight,
            x: f32::NAN,
            y: f32::INFINITY,
            vx: f32::NEG_INFINITY,
            vy: f32::NAN,
            impact: f32::INFINITY,
            min_x: 1500,
            max_x: 1200,
            ..*p
        };
    }
    let shrunk = Rect::new(0, 0, 1000, 1040);
    let shrunk_max = shrunk.right() - TEST_SIZE.x;
    (w_bad.work, w_bad.areas, w_bad.home_area) = (shrunk, vec![shrunk], shrunk);
    w_bad.handle(Event::Windows(vec![]));
    w_bad.handle(Event::Tick { now: MonoMs(32) });
    assert!(w_bad.pos.x >= 0 && w_bad.pos.x <= shrunk_max);
    if w_bad.behavior() == Behavior::Pounce {
        let pc = pounce_state(&w_bad);
        assert_pounce_finite(&pc);
        assert!(pc.min_x >= 0 && pc.max_x <= shrunk_max);
    }
}

#[test]
fn pounce_vanished_window_top_during_flight_falls_back_to_work_floor() {
    let (mut w, t0) = spawn_on_window_top(Rect::new(640, 900, 360, 140), 61);
    let wf = w.terrain.work_floor().id;
    let mut now = t0 + 16;
    perform_pounce(&mut w, now);
    while !w.behavior.is_pounce_in_flight() {
        now += 16;
        w.handle(Event::Tick { now: MonoMs(now) });
    }
    w.handle(Event::Windows(vec![]));
    w.landing_impact = 0.0;
    now += 16;
    w.handle(Event::Tick { now: MonoMs(now) });
    if w.behavior() == Behavior::Pounce {
        let p = pounce_state(&w);
        assert_pounce_finite(&p);
        assert_eq!(
            (p.surface, p.ground_y, p.min_x, p.max_x),
            (wf, TEST_FLOOR_Y, 0, TEST_MAX_X)
        );
    }
    let end = tick_pounce_done(&mut w, now);
    assert_ground_landing(&w, wf, end, 0.30);
}

#[test]
fn pounce_expired_finalization_keeps_landing_and_embarrassed_consistent() {
    // 1. 地面蓄力期直接超时。
    let mut w_floor = floor_world(700, 71);
    let wf_floor = w_floor.terrain.work_floor().id;
    perform_pounce(&mut w_floor, 16);
    (w_floor.landing_fx_ms, w_floor.landing_impact) = (None, 0.0);
    w_floor.handle(Event::Tick { now: MonoMs(2000) });
    assert_ground_landing(&w_floor, wf_floor, 2000, 0.35);

    // 2. 窗顶蓄力期撤窗后直接超时：expired 回退 work_floor。
    let win_rect = Rect::new(620, 620, 360, 300);
    let (mut w_top, t0) = spawn_on_window_top(win_rect, 72);
    let wf_top = w_top.terrain.work_floor().id;
    perform_pounce(&mut w_top, t0 + 16);
    w_top.handle(Event::Windows(vec![]));
    (w_top.landing_fx_ms, w_top.landing_impact) = (None, 0.0);
    w_top.handle(Event::Tick {
        now: MonoMs(t0 + 2000),
    });
    assert_ground_landing(&w_top, wf_top, t0 + 2000, 0.35);

    // 3. 已进入 Landing 且支撑面未变时超时：不重复发射 LandingEvent，仍写尴尬标记。
    let mut w_land = floor_world(700, 73);
    perform_pounce(&mut w_land, 16);
    tick_until_landing(&mut w_land, 16);
    (w_land.landing_fx_ms, w_land.landing_impact) = (None, 0.0);
    w_land.handle(Event::Tick { now: MonoMs(1600) });
    assert_eq!(w_land.behavior(), Behavior::Idle);
    assert_eq!(w_land.landing_impact, 0.0);
    assert_eq!(w_land.behavior.last_embarrassed_at, Some(MonoMs(1600)));

    // 4. 已进入 Landing 的窗顶在 expired 前消失：补发落至 work_floor 的 LandingEvent。
    let (mut w_gone, t1) = spawn_on_window_top(win_rect, 74);
    let wf_gone = w_gone.terrain.work_floor().id;
    perform_pounce(&mut w_gone, t1 + 16);
    tick_until_landing(&mut w_gone, t1 + 16);
    w_gone.handle(Event::Windows(vec![]));
    (w_gone.landing_fx_ms, w_gone.landing_impact) = (None, 0.0);
    w_gone.handle(Event::Tick {
        now: MonoMs(t1 + 2000),
    });
    assert_ground_landing(&w_gone, wf_gone, t1 + 2000, 0.35);
}
