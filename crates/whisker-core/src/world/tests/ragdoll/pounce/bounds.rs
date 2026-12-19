//! 扑跃工作区边界、窗顶安全带与地面阻挡窗口夹取回归测试。

use super::*;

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
