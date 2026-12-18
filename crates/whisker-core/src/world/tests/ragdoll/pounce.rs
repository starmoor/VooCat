//! 扑跃物理位移、边界阻挡夹取与跳跃飞行态零地面影子回归测试。

use super::*;

#[test]
fn pounce_launches_with_horizontal_displacement_gravity_and_landing_cushion() {
    let work = Rect::new(0, 0, 1920, 1040);
    let floor_y = work.y + work.h - 288;
    let start_x = 600;
    let mut w = World::new(Point::new(start_x, floor_y), Point::new(192, 288), work, 11);
    w.handle(Event::Tick { now: MonoMs(0) });
    // 光标在右侧，猫应朝右蓄力并真实向前扑跃。
    w.handle(Event::Cursor {
        pos: Point::new(start_x + 260, floor_y + 180),
        on_body: false,
    });
    w.handle(Event::Perform {
        behavior: Behavior::Pounce,
        now: MonoMs(16),
    });
    assert_eq!(w.behavior(), Behavior::Pounce);

    let mut now = 16u64;
    let mut min_y = floor_y;
    let mut saw_still_anticipation = false;
    let mut max_dust = 0.0f32;
    for step in 0..70 {
        now += 16;
        w.handle(Event::Tick { now: MonoMs(now) });
        if step < 12 && w.pos.x == start_x && w.pos.y == floor_y {
            saw_still_anticipation = true;
        }
        min_y = min_y.min(w.pos.y);
        max_dust = max_dust.max(w.rig_pose(MonoMs(now)).landing_dust);
        if w.behavior() != Behavior::Pounce && step > 25 {
            break;
        }
    }
    assert!(saw_still_anticipation, "扑跃蓄力阶段应原地低伏");
    assert!(
        min_y < floor_y - 15,
        "扑跃腾空阶段应按 FALL_G 抛物线离地，min_y={min_y} floor_y={floor_y}"
    );
    assert!(
        w.pos.x > start_x + 60,
        "扑跃应产生真实水平位移，start_x={start_x} end_x={}",
        w.pos.x
    );
    assert_eq!(w.pos.y, floor_y, "扑跃落地应精准回到地面线");
    assert!(
        max_dust > 0.2,
        "扑跃落地应触发缓冲扬尘，max_dust={max_dust}"
    );
    assert_eq!(w.behavior(), Behavior::Idle);
}

#[test]
fn pounce_clamps_within_work_bounds_window_top_and_blockers() {
    use crate::{apps::Category, perceive::WindowInfo};

    let work = Rect::new(0, 0, 1920, 1040);
    let size = Point::new(192, 288);
    let floor_y = work.y + work.h - size.y;
    let max_x = work.right() - size.x;

    // 1. 工作区右边缘朝右扑跃：不得越出工作区右边界。
    let mut w_edge = World::new(Point::new(max_x - 20, floor_y), size, work, 12);
    w_edge.handle(Event::Tick { now: MonoMs(0) });
    w_edge.handle(Event::Perform {
        behavior: Behavior::Pounce,
        now: MonoMs(16),
    });
    let mut now = 16u64;
    for _ in 0..70 {
        now += 16;
        w_edge.handle(Event::Tick { now: MonoMs(now) });
        assert!(
            w_edge.pos.x <= max_x && w_edge.pos.x >= work.x,
            "扑跃不得越出工作区：x={} max_x={max_x}",
            w_edge.pos.x
        );
    }
    assert_eq!(w_edge.pos.y, floor_y);

    // 2. 窗顶平台右缘附近朝右扑跃：不得跌出窗顶安全带。
    let win_rect = Rect::new(600, 620, 360, 300);
    let mut w_top = World::new(Point::new(720, 350), size, work, 13);
    w_top.handle(Event::Windows(vec![WindowInfo {
        id: 77,
        pid: 77,
        rect: win_rect,
        title: "Editor".into(),
        app: "code.exe".into(),
        category: Category::Other,
        minimized: false,
        fullscreen: false,
    }]));
    w_top.handle(Event::Tick { now: MonoMs(0) });
    // 轻提松手让猫落到窗顶上绑定支撑。
    w_top.handle(Event::DragStart {
        pos: Point::new(816, 450),
    });
    w_top.handle(Event::DragEnd);
    let mut t = 0u64;
    for _ in 0..80 {
        t += 16;
        w_top.handle(Event::Tick { now: MonoMs(t) });
        if w_top.support.is_some_and(|s| !s.is_work_floor()) && w_top.behavior() == Behavior::Idle {
            break;
        }
    }
    assert!(
        w_top.support.is_some_and(|s| !s.is_work_floor()),
        "测试前置：猫应已落在窗顶并绑定 WindowTop 支撑"
    );
    let top_y = w_top.pos.y;
    let plat = w_top
        .terrain
        .platforms()
        .iter()
        .find(|p| !p.id.is_work_floor())
        .copied()
        .expect("应存在窗顶平台");
    w_top.handle(Event::Perform {
        behavior: Behavior::Pounce,
        now: MonoMs(t),
    });
    for _ in 0..70 {
        t += 16;
        w_top.handle(Event::Tick { now: MonoMs(t) });
        let foot_x = w_top.pos.x + size.x / 2;
        assert!(
            foot_x >= plat.safe_l && foot_x <= plat.safe_r,
            "窗顶扑跃不得跌出安全带：foot_x={foot_x} safe=[{}, {}]",
            plat.safe_l,
            plat.safe_r
        );
    }
    assert_eq!(w_top.pos.y, top_y, "窗顶扑跃后应稳稳落回同一窗顶");
    assert!(w_top.support.is_some_and(|s| !s.is_work_floor()));

    // 3. 地面前方存在阻挡窗口时朝右扑跃：水平位移应夹在障碍窗外，不穿入窗口。
    let blocker = Rect::new(820, floor_y, 320, 288);
    let mut w_blk = World::new(Point::new(660, floor_y), size, work, 14);
    w_blk.handle(Event::Windows(vec![WindowInfo {
        id: 88,
        pid: 88,
        rect: blocker,
        title: "Blocker".into(),
        app: "app.exe".into(),
        category: Category::Other,
        minimized: false,
        fullscreen: false,
    }]));
    w_blk.handle(Event::Tick { now: MonoMs(0) });
    w_blk.handle(Event::Perform {
        behavior: Behavior::Pounce,
        now: MonoMs(16),
    });
    let mut bt = 16u64;
    for _ in 0..70 {
        bt += 16;
        w_blk.handle(Event::Tick { now: MonoMs(bt) });
        let foot_x = w_blk.pos.x + size.x / 2;
        assert!(
            foot_x <= blocker.x,
            "地面扑跃不应穿入阻挡窗口内部：foot_x={foot_x} blocker.x={}",
            blocker.x
        );
    }
    assert_eq!(w_blk.pos.y, floor_y);
}

#[test]
fn airborne_jump_flight_has_zero_ground_shadow_even_with_active_landing_fx() {
    use super::super::terrain_jump::{WORK, make_win};
    let size = Point::new(192, 288);
    let floor_y = WORK.y + WORK.h - size.y;
    let mut w = World::new(Point::new(500, floor_y), size, WORK, 21);
    w.handle(Event::Tick { now: MonoMs(0) });

    let target = Rect::new(700, 820, 420, 220);
    w.handle(Event::Windows(vec![make_win(2, 20, target)]));
    w.handle(Event::Tick { now: MonoMs(100) });
    w.request_jump_highest(MonoMs(120))
        .expect("应可起跳至目标窗顶");

    let mut now = 120u64;
    let mut saw_flight = false;
    for _ in 0..240 {
        now += 16;
        w.handle(Event::Tick { now: MonoMs(now) });
        if w.behavior.is_jump_in_flight() {
            // 即便残留上一跳的 landing_fx_ms，飞行态仍必须零地面影子与零扬尘。
            w.landing_fx_ms = Some(100);
            w.landing_impact = 0.8;
            let pose = w.pose(MonoMs(now));
            assert_eq!(pose.ground_alpha, 0.0, "JumpPhase::Flight 严禁地面影子");
            assert_eq!(pose.landing_dust, 0.0, "JumpPhase::Flight 严禁扬尘");
            saw_flight = true;
            break;
        }
    }
    assert!(saw_flight, "应进入跳跃飞行段");
}

const TEST_WORK: Rect = Rect::new(0, 0, 1920, 1040);
const TEST_SIZE: Point = Point::new(192, 288);
const TEST_FLOOR_Y: i32 = 1040 - 288;
const TEST_MAX_X: i32 = 1920 - 192;

fn pounce_state(w: &World) -> crate::behavior::state::PounceState {
    match w.behavior.runner.active.payload {
        crate::behavior::ActionPayload::Pounce(p) => p,
        ref other => panic!("期望 ActionPayload::Pounce，实际为 {other:?}"),
    }
}

fn assert_pounce_finite(p: &crate::behavior::state::PounceState) {
    assert!(
        p.x.is_finite()
            && p.y.is_finite()
            && p.vx.is_finite()
            && p.vy.is_finite()
            && p.impact.is_finite()
            && p.min_x <= p.max_x,
        "PounceState 非法：{p:?}"
    );
}

fn set_cursor(w: &mut World, x: i32, y: i32) {
    let pos = Point::new(x, y);
    w.handle(Event::Mouse {
        pos,
        kind: MouseKind::Move,
        now: MonoMs(0),
    });
    w.handle(Event::Cursor {
        pos,
        on_body: false,
    });
}

fn floor_world(x: i32, seed: u64) -> World {
    let mut w = World::new(Point::new(x, TEST_FLOOR_Y), TEST_SIZE, TEST_WORK, seed);
    w.handle(Event::Tick { now: MonoMs(0) });
    w
}

fn perform_pounce(w: &mut World, now: u64) {
    w.handle(Event::Perform {
        behavior: Behavior::Pounce,
        now: MonoMs(now),
    });
}

fn tick_pounce_done(w: &mut World, mut now: u64) -> u64 {
    for _ in 0..80 {
        if w.behavior() != Behavior::Pounce {
            break;
        }
        now += 16;
        w.handle(Event::Tick { now: MonoMs(now) });
    }
    now
}

fn tick_until_landing(w: &mut World, mut now: u64) -> u64 {
    while pounce_state(w).phase != crate::behavior::state::PouncePhase::Landing {
        now += 16;
        w.handle(Event::Tick { now: MonoMs(now) });
    }
    now
}

fn spawn_on_window_top(win_rect: Rect, seed: u64) -> (World, u64) {
    use super::super::terrain_jump::make_win;
    let dx = (win_rect.x + win_rect.w / 2 - TEST_SIZE.x / 2).clamp(0, TEST_MAX_X);
    let dy = (win_rect.y - TEST_SIZE.y - 60).max(0);
    let mut w = World::new(Point::new(dx, dy), TEST_SIZE, TEST_WORK, seed);
    w.handle(Event::Windows(vec![make_win(77, 77, win_rect)]));
    w.handle(Event::Tick { now: MonoMs(0) });
    w.handle(Event::DragStart {
        pos: Point::new(dx + TEST_SIZE.x / 2, dy + 40),
    });
    w.handle(Event::DragEnd);
    let mut t = 0u64;
    for _ in 0..100 {
        t += 16;
        w.handle(Event::Tick { now: MonoMs(t) });
        if w.support.is_some_and(|s| !s.is_work_floor()) && w.behavior() == Behavior::Idle {
            break;
        }
    }
    assert!(w.support.is_some_and(|s| !s.is_work_floor()));
    (w, t)
}

fn assert_ground_landing(w: &World, wf: crate::terrain::SurfaceId, now: u64, min_impact: f32) {
    assert_eq!(
        (w.behavior(), w.pos.y, w.support),
        (Behavior::Idle, TEST_FLOOR_Y, Some(wf))
    );
    assert!(!w.support_lost() && w.landing_fx_surface == crate::pose::LandingSurface::Ground);
    assert!(w.landing_impact >= min_impact && w.landing_impact <= 0.85);
    assert_eq!(w.behavior.last_embarrassed_at, Some(MonoMs(now)));
}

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
    use super::super::terrain_jump::make_win;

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
