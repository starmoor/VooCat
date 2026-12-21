//! 跳下边缘避窗、体格跳跃包络与连续多跳路由回归测试。
//! 子模块导航：垫脚窗绕障、拖拽微抖阻尼与方向选窗用例 `routing_and_jitter`。

mod routing_and_jitter;

use super::{
    terrain_jump::{WIN_SIZE, WORK, land_cat_on_window, make_win, world_on_floor},
    *,
};
use crate::{
    geom::floor_y,
    stats::{Delta, Stat},
    terrain::{
        JUMP_UP_MAX_Y, JumpEnvelope, SURFACE_STABLE_MS, SurfaceId, USE_FIXED_DEV_ENVELOPE,
        foot_to_win, padded_blocker_x, win_to_foot,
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
    // 0. 常规 1080p 屏上 3/4 屏高窗口（y=280，高差 718 <= 800）可从地面一跳直达并一跳回地。
    let mut w_one = world_on_floor(300);
    w_one.handle(Event::Windows(vec![make_win(
        9,
        90,
        Rect::new(420, 280, 360, 740),
    )]));
    w_one.handle(Event::Tick { now: MonoMs(116) });
    let direct = w_one
        .request_jump_route(Some(9), MonoMs(116))
        .expect("3/4 屏高窗口应可一跳直达");
    assert_eq!(direct.len(), 1);

    // 使用高屏工作区（1920×1800，wf_y = 1758）验证跨单跳包络的两跳上高窗与两跳回地。
    let tall_work = Rect::new(0, 0, 1920, 1800);
    let tall_world = |x: i32| {
        let fy = floor_y(&tall_work, &Rect::new(x, 0, WIN_SIZE.x, WIN_SIZE.y));
        let mut world = World::new(Point::new(x, fy), WIN_SIZE, tall_work, 7);
        world.handle(Event::Tick { now: MonoMs(100) });
        world
    };

    // 1. 地面两跳上高窗（1758 -> 1150 -> 550，单跳差 1208 > 800）。
    let mut w = tall_world(120); // foot_x = 216
    let mut t = 100;
    let step = Rect::new(300, 1150, 260, 620);
    let top = Rect::new(600, 550, 300, 1220);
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
    let mut wh = tall_world(120);
    wh.handle(Event::Windows(vec![
        make_win(2, 20, top),
        make_win(1, 10, step),
    ]));
    wh.handle(Event::Tick { now: MonoMs(116) });
    let hi = wh.request_jump_highest(MonoMs(116)).expect("应选中最高窗");
    assert_eq!(hi.len(), 2);
    assert_eq!(hi.last().target.window_id(), Some(2));

    // 3. 超高窗两跳下回地面（450 -> 1050 -> 1758，单跳差 1308 > 1000）。
    let mut wd = tall_world(100);
    let mut td = 100;
    let mid = Rect::new(260, 1050, 300, 720); // pad_l = 226
    let high = Rect::new(600, 450, 300, 1320);
    wd.handle(Event::Windows(vec![
        make_win(2, 20, high),
        make_win(1, 10, mid),
    ]));
    place_cat_on_rect(&mut wd, 750, 450, &mut td);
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
    let mut ws = tall_world(100);
    let mut ts = 100;
    ws.behavior.nest = Point::new(
        40,
        floor_y(&tall_work, &Rect::new(0, 0, WIN_SIZE.x, WIN_SIZE.y)),
    );
    ws.handle(Event::Tick { now: MonoMs(ts) });
    ws.handle(Event::Windows(vec![
        make_win(2, 20, high),
        make_win(1, 10, mid),
    ]));
    place_cat_on_rect(&mut ws, 750, 450, &mut ts);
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
