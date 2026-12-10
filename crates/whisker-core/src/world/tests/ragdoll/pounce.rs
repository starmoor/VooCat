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
