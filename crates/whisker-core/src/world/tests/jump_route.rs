//! 跳下边缘避窗、体格跳跃包络、连续多跳路由与拖拽微抖阻尼回归测试。

use super::{
    terrain_jump::{WIN_SIZE, WORK, land_cat_on_window, make_win, world_on_floor},
    *,
};
use crate::{
    behavior::{ActionPayload, PlanStep, StepFail, WalkPurpose},
    geom::floor_y,
    stats::{Delta, Stat},
    terrain::{
        JUMP_UP_MAX_Y, JumpEnvelope, JumpRoute, RouteQuery, SURFACE_STABLE_MS, SurfaceId,
        USE_FIXED_DEV_ENVELOPE, foot_to_win, padded_blocker_x, plan_jump_route_to, win_to_foot,
    },
};

fn place_cat_on_rect(w: &mut World, foot_x: i32, y: i32, t: &mut u64) {
    let tw = foot_to_win(Point::new(foot_x, y), &w.rect(), 1.0);
    w.handle(Event::DragStart {
        pos: Point::new(0, 0),
    });
    w.handle(Event::DragDelta {
        dx: tw.x - w.pos.x,
        dy: tw.y - w.pos.y,
    });
    w.handle(Event::DragEnd);
    for _ in 0..20 {
        *t += 16;
        w.handle(Event::Tick { now: MonoMs(*t) });
    }
}

#[test]
fn jump_down_walks_to_edge_and_avoids_window_body() {
    let mut w = world_on_floor(500);
    let mut t = 100;
    let win = Rect::new(500, 620, 400, 400); // safe: 528..872, pad: 466..934
    let (pad_l, pad_r) = padded_blocker_x(win, 1.0);
    land_cat_on_window(&mut w, 1, 10, win, &mut t);

    let route = w
        .request_jump_route(Some(0), MonoMs(t))
        .expect("应能跳回地面");
    assert_eq!(route.len(), 1);
    let first = route.first();
    assert!(
        first.takeoff_x == 528 || first.takeoff_x == 872,
        "起跳点应在窗缘：takeoff_x={}",
        first.takeoff_x
    );
    assert!(
        first.land_x <= pad_l || first.land_x >= pad_r,
        "落点应在窗口外扩之外：land_x={} pad=({pad_l},{pad_r})",
        first.land_x
    );

    for _ in 0..360 {
        t += 16;
        w.handle(Event::Tick { now: MonoMs(t) });
        if w.support() == Some(SurfaceId::WorkFloor(0)) {
            break;
        }
    }
    assert_eq!(w.support(), Some(SurfaceId::WorkFloor(0)));
    let fx = win_to_foot(w.pos, &w.rect(), 1.0).x;
    assert!(fx <= pad_l || fx >= pad_r, "实际落点不应在窗内：fx={fx}");
}

#[test]
fn jump_down_skips_blocked_side_full_width_and_exits_floating_window() {
    // 1. 左侧紧贴高阻挡窗，即使猫更靠近左边也必须改从右侧边缘跳下。
    let mut w = world_on_floor(100);
    let mut t = 100;
    let left_wall = Rect::new(100, 400, 400, 620); // right=500, pad_r=534
    let cur_win = Rect::new(500, 620, 300, 400); // safe: 528..772, pad: 466..834
    w.handle(Event::Windows(vec![
        make_win(1, 10, left_wall),
        make_win(2, 20, cur_win),
    ]));
    place_cat_on_rect(&mut w, 560, 620, &mut t);
    let route = w
        .request_jump_route(Some(0), MonoMs(t))
        .expect("右侧空旷时应从右缘跳下");
    assert_eq!(route.first().takeoff_x, 772);
    assert!(route.first().land_x >= 834, "route={route:?}");

    // 2. 全宽最大化宽度窗口：两侧均无窗外地面落点，拒绝原地跳进窗内。
    let mut w2 = world_on_floor(500);
    let mut t2 = 100;
    let full = Rect::new(0, 620, 1920, 420);
    land_cat_on_window(&mut w2, 3, 30, full, &mut t2);
    assert!(
        w2.request_jump_route(Some(0), MonoMs(t2)).is_err(),
        "全宽窗无窗外落点应拒绝跳下"
    );

    // 3. 悬空短窗（底边高于地面猫头顶）：同样不得从窗中间穿下，须走到边缘跳向窗外。
    let mut w3 = world_on_floor(200);
    let mut t3 = 100;
    let floating = Rect::new(600, 600, 300, 140); // safe: 628..872, pad: 566..934
    land_cat_on_window(&mut w3, 4, 40, floating, &mut t3);
    let fl_route = w3
        .request_jump_route(Some(0), MonoMs(t3))
        .expect("悬空窗应能从边缘跳下");
    let leg = fl_route.first();
    assert!(leg.takeoff_x == 628 || leg.takeoff_x == 872);
    assert!(leg.land_x <= 566 || leg.land_x >= 934, "leg={leg:?}");
}

#[test]
fn jump_envelope_dev_fixed_and_body_modulation() {
    const { assert!(USE_FIXED_DEV_ENVELOPE) };
    assert_eq!(JumpEnvelope::effective(8.5, 5.0), JumpEnvelope::DEV_FIXED);

    let base = JumpEnvelope::from_body(4.5, 35.0);
    let strong = JumpEnvelope::from_body(4.5, 90.0);
    let heavy = JumpEnvelope::from_body(9.5, 35.0);
    assert!(strong.up_max_y > base.up_max_y);
    assert!(strong.up_max_dx > base.up_max_dx);
    assert!(heavy.up_max_y < base.up_max_y);
    assert!(heavy.up_max_dx < base.up_max_dx);

    let non_finite = JumpEnvelope::from_body(f32::NAN, f32::INFINITY);
    assert_eq!(non_finite, base);

    let hi = JumpEnvelope::from_body(0.1, 999.0);
    let lo = JumpEnvelope::from_body(99.0, -50.0);
    assert!(hi.up_max_y.is_finite() && hi.up_max_y <= JUMP_UP_MAX_Y * 1.28 + 1e-3);
    assert!(lo.up_max_y.is_finite() && lo.up_max_y >= JUMP_UP_MAX_Y * 0.72 - 1e-3);
}

#[test]
fn two_hop_up_highest_down_and_sleep_return() {
    // 1. 地面两跳上高窗（998 -> 800 -> 560，单跳差 438 > 280）。
    let mut w = world_on_floor(120); // foot_x = 216
    let mut t = 100;
    let step = Rect::new(300, 800, 260, 220);
    let top = Rect::new(600, 560, 300, 460);
    w.handle(Event::Windows(vec![
        make_win(2, 20, top),
        make_win(1, 10, step),
    ]));
    t += 16;
    w.handle(Event::Tick { now: MonoMs(t) });

    let route = w
        .request_jump_route(Some(2), MonoMs(t))
        .expect("应规划两跳上高窗");
    assert_eq!(route.len(), 2);
    assert_eq!(route.first().target.window_id(), Some(1));
    assert_eq!(route.last().target.window_id(), Some(2));
    for _ in 0..800 {
        t += 16;
        w.handle(Event::Tick { now: MonoMs(t) });
        if w.support() == Some(SurfaceId::WindowTop { id: 2, pid: 20 }) {
            break;
        }
    }
    assert_eq!(w.support(), Some(SurfaceId::WindowTop { id: 2, pid: 20 }));
    assert!(
        w.request_jump_highest(MonoMs(t)).is_err(),
        "已在最高窗应返回错误"
    );

    // 2. request_jump_highest 从地面自动选最高窗（2 跳）。
    let mut wh = world_on_floor(120);
    wh.handle(Event::Windows(vec![
        make_win(2, 20, top),
        make_win(1, 10, step),
    ]));
    wh.handle(Event::Tick { now: MonoMs(116) });
    let hi = wh.request_jump_highest(MonoMs(116)).expect("应选中最高窗");
    assert_eq!(hi.len(), 2);
    assert_eq!(hi.last().target.window_id(), Some(2));

    // 3. 超高窗两跳下回地面（420 -> 680 -> 998，单跳差 578 > 520）。
    let mut wd = world_on_floor(100);
    let mut td = 100;
    let mid = Rect::new(260, 680, 300, 340); // pad_l = 226
    let high = Rect::new(600, 420, 300, 600);
    wd.handle(Event::Windows(vec![
        make_win(2, 20, high),
        make_win(1, 10, mid),
    ]));
    place_cat_on_rect(&mut wd, 750, 420, &mut td);
    let down = wd
        .request_jump_route(Some(0), MonoMs(td))
        .expect("应规划两跳回地面");
    assert_eq!(down.len(), 2);
    assert_eq!(down.first().target.window_id(), Some(1));
    assert!(down.last().target.is_work_floor());
    for _ in 0..900 {
        td += 16;
        wd.handle(Event::Tick { now: MonoMs(td) });
        if wd.support() == Some(SurfaceId::WorkFloor(0)) {
            break;
        }
    }
    assert_eq!(wd.support(), Some(SurfaceId::WorkFloor(0)));
    assert!(win_to_foot(wd.pos, &wd.rect(), 1.0).x <= 226);

    // 4. 超高窗犯困回窝：通过稳定中转窗两跳下地并入睡。
    let mut ws = world_on_floor(100);
    let mut ts = 100;
    ws.behavior.nest = Point::new(40, floor_y(&WORK, &Rect::new(0, 0, WIN_SIZE.x, WIN_SIZE.y)));
    ws.handle(Event::Tick { now: MonoMs(ts) });
    ws.handle(Event::Windows(vec![
        make_win(2, 20, high),
        make_win(1, 10, mid),
    ]));
    place_cat_on_rect(&mut ws, 750, 420, &mut ts);
    ts += SURFACE_STABLE_MS + 200;
    ws.handle(Event::Tick { now: MonoMs(ts) });
    ws.stats.apply_deltas(&[Delta {
        stat: Stat::Fatigue,
        amount: 100.0,
    }]);
    let mut slept_on_floor = false;
    for _ in 0..1200 {
        ts += 16;
        ws.handle(Event::Tick { now: MonoMs(ts) });
        if ws.behavior() == Behavior::Sleep && ws.support() == Some(SurfaceId::WorkFloor(0)) {
            slept_on_floor = true;
            break;
        }
    }
    assert!(slept_on_floor, "超高窗犯困应经稳定中转窗两跳下地回窝睡觉");
}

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
