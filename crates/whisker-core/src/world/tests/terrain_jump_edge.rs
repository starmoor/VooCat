//! 窗口地形与跳跃边界回归测试：瞬移护栏、遮挡保留、宽限期隔离、布局复位、斜向扫描与自主门控。
//! 子模块导航：快通道恢复、自主跳跃门控与存档地面线对齐测试 `gates_and_restore`。

use super::{
    terrain_jump::{
        WIN_SIZE, WORK, force_world_behavior, land_cat_on_window, make_win, tracked, world_on_floor,
    },
    *,
};
use crate::{
    behavior::{JumpPhase, WanderFrequency},
    geom::floor_y,
    mind::FlavorReason,
    stats::{Delta, Stat},
    terrain::{
        COYOTE_LOST_MS, JumpArc, SURFACE_STABLE_MS, SurfaceId, TerrainMap, foot_to_win, win_to_foot,
    },
};

#[test]
fn right_edge_shrink_beyond_guard_does_not_teleport_cat() {
    let mut w = world_on_floor(800);
    let mut t = 100;
    let wide = Rect::new(200, 650, 900, 300);
    w.handle(Event::Windows(vec![make_win(1, 10, wide)]));
    // 把猫放到宽窗靠右（foot.x = 1000），左边界不变但右边界骤缩 650px（clamp 位移 > 400）。
    let target_win = foot_to_win(Point::new(1000, 650), &w.rect(), 1.0);
    w.handle(Event::DragStart {
        pos: Point::new(0, 0),
    });
    w.handle(Event::DragDelta {
        dx: target_win.x - w.pos.x,
        dy: target_win.y - w.pos.y,
    });
    w.handle(Event::DragEnd);
    for _ in 0..15 {
        t += 20;
        w.handle(Event::Tick { now: MonoMs(t) });
    }
    let before = w.pos;
    let shrunk = Rect::new(200, 650, 250, 300);
    t += 100;
    w.handle(Event::WindowTracked {
        id: 1,
        state: Some(tracked(1, 10, shrunk)),
        now: MonoMs(t),
    });
    assert_eq!(w.pos, before, "右边界骤缩导致钳位 > 400px 不得拖走猫");
    t += COYOTE_LOST_MS + 20;
    w.handle(Event::WindowTracked {
        id: 1,
        state: Some(tracked(1, 10, shrunk)),
        now: MonoMs(t),
    });
    assert_eq!(w.behavior(), Behavior::Drop);
}

#[test]
fn local_occlusion_records_occluded_and_preserves_lower_occluder() {
    let mut w = world_on_floor(500);
    let mut t = 100;
    let mid = Rect::new(300, 650, 500, 300);
    let hidden = Rect::new(320, 720, 460, 260);
    land_cat_on_window(&mut w, 1, 10, mid, &mut t);
    let before = w.pos;

    // 上方窄弹窗只盖住猫脚底（mid 两侧仍可见，且 mid 宽度未缩）。
    let popup = Rect::new(470, 500, 160, 260);
    t += 100;
    w.handle(Event::Tick { now: MonoMs(t) });
    w.handle(Event::Windows(vec![
        make_win(99, 99, popup),
        make_win(1, 10, mid),
        make_win(2, 20, hidden),
    ]));
    assert_eq!(w.pos, before, "脚下局部被遮挡不得横向滑开");
    assert_eq!(
        w.terrain()
            .find_platform(SurfaceId::WindowTop { id: 2, pid: 20 }, 550),
        None
    );

    // 宽限期内快通道上报 mid 仍可见，不得清除 Occluded；满 240ms 后转 Drop。
    t += 100;
    w.handle(Event::WindowTracked {
        id: 1,
        state: Some(tracked(1, 10, mid)),
        now: MonoMs(t),
    });
    assert_eq!(w.pos, before);
    t += COYOTE_LOST_MS;
    w.handle(Event::WindowTracked {
        id: 1,
        state: Some(tracked(1, 10, mid)),
        now: MonoMs(t),
    });
    assert_eq!(w.behavior(), Behavior::Drop);
    // 非 vanished 失撑仅清 mid 自身段，不清空 mid 的 occluder，避免 hidden 被误复活。
    assert_eq!(
        w.terrain()
            .find_platform(SurfaceId::WindowTop { id: 1, pid: 10 }, 550),
        None
    );
    assert_eq!(
        w.terrain()
            .find_platform(SurfaceId::WindowTop { id: 2, pid: 20 }, 550),
        None
    );
}

#[test]
fn vanished_window_clears_occluder_and_reveals_lower_platform() {
    let mut w = world_on_floor(500);
    let mut t = 100;
    let top = Rect::new(300, 620, 440, 300);
    let below = Rect::new(320, 720, 400, 260);
    w.handle(Event::Windows(vec![
        make_win(1, 10, top),
        make_win(2, 20, below),
    ]));
    let tw = foot_to_win(Point::new(520, 620), &w.rect(), 1.0);
    w.handle(Event::DragStart {
        pos: Point::new(0, 0),
    });
    w.handle(Event::DragDelta {
        dx: tw.x - w.pos.x,
        dy: tw.y - w.pos.y,
    });
    w.handle(Event::DragEnd);
    for _ in 0..15 {
        t += 20;
        w.handle(Event::Tick { now: MonoMs(t) });
    }
    assert_eq!(
        w.terrain()
            .find_platform(SurfaceId::WindowTop { id: 2, pid: 20 }, 520),
        None
    );
    t += 100;
    w.handle(Event::WindowTracked {
        id: 1,
        state: None,
        now: MonoMs(t),
    });
    t += COYOTE_LOST_MS + 20;
    w.handle(Event::WindowTracked {
        id: 1,
        state: None,
        now: MonoMs(t),
    });
    assert_eq!(w.behavior(), Behavior::Drop);
    assert!(
        w.terrain()
            .find_platform(SurfaceId::WindowTop { id: 2, pid: 20 }, 520)
            .is_some(),
        "快通道确认窗消失时应清掉其遮挡矩形并露出下方平台"
    );
}

#[test]
fn slow_channel_downward_teleport_keeps_moved_window_and_catches_drop() {
    let mut w = world_on_floor(500);
    let mut t = 100;
    let upper = Rect::new(350, 380, 400, 200);
    land_cat_on_window(&mut w, 4, 40, upper, &mut t);
    let lower = Rect::new(350, 840, 400, 200);
    t += 50;
    w.handle(Event::Tick { now: MonoMs(t) });
    w.handle(Event::Windows(vec![make_win(4, 40, lower)]));
    t += COYOTE_LOST_MS + 20;
    w.handle(Event::WindowTracked {
        id: 4,
        state: Some(tracked(4, 40, lower)),
        now: MonoMs(t),
    });
    assert_eq!(w.behavior(), Behavior::Drop);
    // 慢通道已将窗 4 重建到 lower，下落时必须接住而不是隧穿。
    assert!(
        w.terrain()
            .find_platform(SurfaceId::WindowTop { id: 4, pid: 40 }, 550)
            .is_some()
    );
    for _ in 0..80 {
        t += 16;
        w.handle(Event::Tick { now: MonoMs(t) });
        if w.support().is_some() {
            break;
        }
    }
    assert_eq!(w.support(), Some(SurfaceId::WindowTop { id: 4, pid: 40 }));
    assert_eq!(win_to_foot(w.pos, &w.rect(), 1.0).y, lower.y);
}

#[test]
fn grace_period_freezes_walk_and_blocks_ghost_jump_from_work_floor() {
    let mut w = world_on_floor(500);
    let mut t = 100;
    let rect = Rect::new(350, 420, 400, 260);
    let nearby_floor_win = Rect::new(350, 780, 400, 260);
    land_cat_on_window(&mut w, 1, 10, rect, &mut t);
    let before = w.pos;

    // 慢通道移走支撑窗（仅丢失 1 次，进入 240ms 宽限期），下方仍有靠近地面的窗口。
    t += 50;
    w.handle(Event::Tick { now: MonoMs(t) });
    w.handle(Event::Windows(vec![make_win(2, 20, nearby_floor_win)]));
    assert_eq!(w.behavior(), Behavior::Idle);
    assert!(
        w.request_jump(Some(2), MonoMs(t)).is_err(),
        "宽限期内缺失窗顶不得回退 WorkFloor 发起幽灵跳"
    );

    // 宽限期内强制追光标，纵坐标不得斜向下掉向 WorkFloor。
    w.handle(Event::InputAvailable(true));
    w.handle(Event::Mouse {
        pos: Point::new(100, 900),
        kind: MouseKind::Move,
        now: MonoMs(t),
    });
    force_world_behavior(&mut w, Behavior::ChaseCursor, MonoMs(t));
    t += 16;
    w.handle(Event::Tick { now: MonoMs(t) });
    assert_eq!(w.pos, before, "宽限期内 grounded_bounds 应原地冻结");
}

#[test]
fn layout_dpi_change_resets_window_top_and_flight_with_single_move() {
    let rect = Rect::new(350, 620, 400, 300);

    // 1. 站在窗顶时收到 DPI 变化：复位支撑、转 Drop、仅发 1 条 MoveWindow。
    let mut w = world_on_floor(500);
    let mut t = 100;
    land_cat_on_window(&mut w, 1, 10, rect, &mut t);
    let fx = w.handle(Event::Layout {
        size: Point::new(288, 432),
        work: WORK,
        areas: vec![WORK],
        head_offset: Point::new(144, 144),
        scale: 1.5,
    });
    let moves = fx
        .iter()
        .filter(|e| matches!(e, Effect::MoveWindow { .. }))
        .count();
    assert_eq!(moves, 1, "Event::Layout 最多只应发出一条 MoveWindow");
    assert_eq!(w.behavior(), Behavior::Drop);
    assert_ne!(w.support(), Some(SurfaceId::WindowTop { id: 1, pid: 10 }));

    // 2. 跳跃飞行中收到布局尺寸变更：中断飞行转 Drop。
    let mut w = world_on_floor(500);
    let target = Rect::new(400, 780, 360, 260);
    w.handle(Event::Windows(vec![make_win(1, 10, target)]));
    assert!(w.request_jump(Some(1), MonoMs(200)).is_ok());
    let mut t = 200u64;
    for _ in 0..40 {
        t += 16;
        w.handle(Event::Tick { now: MonoMs(t) });
        if w.behavior.jump_phase() == Some(JumpPhase::Flight) {
            break;
        }
    }
    assert_eq!(w.behavior.jump_phase(), Some(JumpPhase::Flight));
    w.handle(Event::Layout {
        size: WIN_SIZE,
        work: Rect::new(0, 0, 1920, 1000),
        areas: vec![Rect::new(0, 0, 1920, 1000)],
        head_offset: Point::new(96, 96),
        scale: 1.0,
    });
    assert_eq!(w.behavior(), Behavior::Drop);
}

mod gates_and_restore;
