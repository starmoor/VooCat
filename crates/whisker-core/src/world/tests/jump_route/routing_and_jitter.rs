//! 跳跃路由的垫脚窗绕障、拖拽微抖阻尼、空路线拒收与方向选窗回归测试。

use super::*;
use crate::{
    behavior::{ActionPayload, PlanStep, StepFail, WalkPurpose},
    terrain::{JumpRoute, RouteQuery, plan_jump_route_to},
};

#[test]
fn floor_walk_uses_stepping_stone_for_tall_blocker() {
    let mut w = world_on_floor(264); // foot_x = 360
    let step = Rect::new(100, 800, 200, 220); // pad: 66..334, safe: 128..272
    let tall = Rect::new(420, 560, 300, 460); // pad: 386..754, safe: 448..692
    w.handle(Event::Tick { now: MonoMs(100) });
    w.handle(Event::Windows(vec![
        make_win(2, 20, tall),
        make_win(1, 10, step),
    ]));
    let t0 = 100 + SURFACE_STABLE_MS + 200;
    w.handle(Event::Tick { now: MonoMs(t0) });

    let fy = floor_y(&WORK, &Rect::new(0, 0, WIN_SIZE.x, WIN_SIZE.y));
    w.with_behavior(|b, ctx| {
        b.force_step_for_test(
            PlanStep::new(
                Behavior::Walk,
                ActionPayload::walk(Point::new(900, fy), WalkPurpose::Wander),
                StepFail::Abort,
            ),
            MonoMs(t0),
            ctx,
        );
    });
    let mut t = t0;
    let mut reached_tall = false;
    for _ in 0..900 {
        t += 16;
        w.handle(Event::Tick { now: MonoMs(t) });
        if w.support() == Some(SurfaceId::WindowTop { id: 2, pid: 20 }) {
            reached_tall = true;
            break;
        }
    }
    assert!(reached_tall, "遇单跳上不去的高窗且近旁有垫脚窗时应连跳上去");
}

#[test]
fn drag_jitter_damped_and_last_tick_preserves_blended_rig() {
    assert_eq!(
        World::new(Point::new(0, 752), WIN_SIZE, WORK, 1).last_tick(),
        None
    );
    let mut w = world_on_floor(500);
    assert_eq!(w.last_tick(), Some(MonoMs(100)));
    let mut t = 116;
    w.handle(Event::Tick { now: MonoMs(t) });
    assert_eq!(w.last_tick(), Some(MonoMs(t)));

    w.handle(Event::DragStart {
        pos: Point::new(596, 860),
    });
    w.handle(Event::DragDelta { dx: 0, dy: -160 });
    for _ in 0..25 {
        t += 16;
        w.handle(Event::Tick { now: MonoMs(t) });
    }
    let blended = w.rig_pose(w.last_tick().unwrap());
    let fallback = w.rig_pose(MonoMs(t + 1));
    assert_eq!(w.last_tick(), Some(MonoMs(t)));
    assert!(blended.dangle.is_finite() && fallback.dangle.is_finite());

    // 连续 ±1px 高频微抖：相对无抖动对照组，加速度与四肢/尾巴单帧额外偏移应极小。
    let mut w_ref = w.clone();
    let mut max_limb_diff = 0.0f32;
    let mut max_tail_diff = 0.0f32;
    for i in 0..24 {
        let dx = if i % 2 == 0 { 1 } else { -1 };
        w.handle(Event::DragDelta { dx, dy: 0 });
        t += 16;
        w.handle(Event::Tick { now: MonoMs(t) });
        w_ref.handle(Event::Tick { now: MonoMs(t) });
        assert!(w.win_accel[0].is_finite() && w.win_accel[0].abs() < 120.0);
        let cur = w.rig_pose(MonoMs(t));
        let base = w_ref.rig_pose(MonoMs(t));
        for leg in 0..4 {
            let d = (cur.legs[leg].paw[0] - base.legs[leg].paw[0])
                .hypot(cur.legs[leg].paw[1] - base.legs[leg].paw[1]);
            max_limb_diff = max_limb_diff.max(d);
        }
        let td = (cur.tail[3][0] - base.tail[3][0]).hypot(cur.tail[3][1] - base.tail[3][1]);
        max_tail_diff = max_tail_diff.max(td);
    }
    assert!(max_limb_diff < 1.0, "max_limb_diff={max_limb_diff}");
    assert!(max_tail_diff < 1.0, "max_tail_diff={max_tail_diff}");

    // 同拍与倒退拍不得改写 win_accel。
    w.handle(Event::DragDelta { dx: 40, dy: 0 });
    t += 50;
    w.handle(Event::Tick { now: MonoMs(t) });
    let accel_before = w.win_accel;
    w.handle(Event::Tick { now: MonoMs(t) });
    w.handle(Event::Tick {
        now: MonoMs(t - 10),
    });
    assert_eq!(w.win_accel, accel_before);
}

#[test]
fn jump_route_rejects_empty_and_keeps_fallback_when_prefer_x_blocked() {
    assert!(JumpRoute::new(Vec::new()).is_none());
    let mut w = world_on_floor(300);
    let mut t = 100;
    let perch = Rect::new(500, 620, 400, 400);
    let wall = Rect::new(900, 100, 950, 920);
    w.handle(Event::Windows(vec![
        make_win(1, 10, perch),
        make_win(2, 11, wall),
    ]));
    t += 16;
    w.handle(Event::Tick { now: MonoMs(t) });
    place_cat_on_rect(&mut w, 700, 620, &mut t);
    let cur = w.support_platform().expect("应在 perch 窗顶");
    let floor_id = w.terrain().work_floor().id;
    let q = RouteQuery {
        terrain: w.terrain(),
        windows: &w.perception().windows,
        cur,
        cur_foot_x: 700,
        now: MonoMs(t),
        require_stable: false,
        env: JumpEnvelope::DEV_FIXED,
    };
    let route = plan_jump_route_to(q, floor_id, Some(1200))
        .expect("prefer_x 落入右侧障碍窗时应保留左侧可达边");
    let (pad_l, _) = padded_blocker_x(perch, 1.0);
    assert!(route.last().land_x <= pad_l);
}

#[test]
fn jump_direction_picks_nearest_higher_and_prefers_lower_window_before_floor() {
    let mut w = world_on_floor(120); // foot_x = 216, floor y = 998
    let low = Rect::new(300, 800, 260, 220);
    let high = Rect::new(600, 560, 300, 460);
    w.handle(Event::Windows(vec![
        make_win(2, 20, high),
        make_win(1, 10, low),
    ]));
    let mut t = 116;
    w.handle(Event::Tick { now: MonoMs(t) });

    // 地面上跳下应报 NoTarget；跳上应选最近的低窗 #1（而非最高窗 #2）。
    assert_eq!(
        w.request_jump_direction(false, MonoMs(t)).unwrap_err(),
        crate::behavior::JumpRejectReason::NoTarget
    );
    let up = w
        .request_jump_direction(true, MonoMs(t))
        .expect("应跳上最近更高窗");
    assert_eq!(up.last().target.window_id(), Some(1));

    // 在高窗 #2 上跳下：优先较低窗 #1 而非直接下地面。
    place_cat_on_rect(&mut w, 750, 560, &mut t);
    let down_win = w
        .request_jump_direction(false, MonoMs(t))
        .expect("高窗跳下应优先低窗");
    assert_eq!(down_win.last().target.window_id(), Some(1));

    // 在低窗 #1 上跳下：无更低窗时回退到地面。
    place_cat_on_rect(&mut w, 430, 800, &mut t);
    let down_floor = w
        .request_jump_direction(false, MonoMs(t))
        .expect("低窗跳下应回落地面");
    assert!(down_floor.last().target.is_work_floor());
}
