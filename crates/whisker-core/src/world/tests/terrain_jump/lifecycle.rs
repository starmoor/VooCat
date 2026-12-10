//! 窗口地形跳跃与生命周期回归测试：目标丢失、窗顶入睡、稳定门控、跨屏掉落与追光标边界。

use super::*;

#[test]
fn inv_t7_jump_target_loss_during_anticipation_and_flight() {
    let target = Rect::new(400, 780, 360, 260);

    // 1. Anticipation 阶段目标消失 -> 无害回 Idle。
    let mut w = world_on_floor(500);
    w.handle(Event::Windows(vec![make_win(1, 10, target)]));
    assert!(w.request_jump(Some(1), MonoMs(200)).is_ok());
    // 推进 1 帧进入 Jump(Anticipation)。
    for step in 1..=20u64 {
        w.handle(Event::Tick {
            now: MonoMs(200 + step * 20),
        });
        if w.behavior() == Behavior::Jump {
            break;
        }
    }
    assert_eq!(w.behavior(), Behavior::Jump);
    assert_eq!(w.behavior.jump_phase(), Some(JumpPhase::Anticipation));
    w.handle(Event::Windows(vec![]));
    w.handle(Event::Tick { now: MonoMs(700) });
    assert_eq!(w.behavior(), Behavior::Idle);

    // 2. Flight 阶段目标移走 > 120px -> 立即切 Drop。
    let mut w = world_on_floor(500);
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
    assert_eq!(w.tracked_window(), Some(1));
    t += 16;
    w.handle(Event::WindowTracked {
        id: 1,
        state: Some(tracked(1, 10, Rect::new(900, 780, 360, 260))),
        now: MonoMs(t),
    });
    t += 16;
    w.handle(Event::Tick { now: MonoMs(t) });
    assert_eq!(w.behavior(), Behavior::Drop);

    // 2b. Flight 抵达前目标轻微下移 60px（落在 (24, 120] 区间）-> 抵达时不对齐过期 p1，转 Drop。
    let mut w = world_on_floor(500);
    w.handle(Event::Windows(vec![make_win(1, 10, target)]));
    assert!(w.request_jump(Some(1), MonoMs(200)).is_ok());
    let mut t = 200u64;
    let mut shifted = false;
    let mut dropped = false;
    for _ in 0..80 {
        t += 16;
        w.handle(Event::Tick { now: MonoMs(t) });
        if !shifted && w.behavior.jump_phase() == Some(JumpPhase::Flight) {
            shifted = true;
            w.handle(Event::WindowTracked {
                id: 1,
                state: Some(tracked(1, 10, Rect::new(400, 840, 360, 200))),
                now: MonoMs(t),
            });
        }
        if w.behavior() == Behavior::Drop {
            dropped = true;
            break;
        }
    }
    assert!(shifted && dropped, "抵达时偏差落在 (24, 120] 应切入 Drop");

    // 3. Flight 正常抵达 -> 绑定 WindowTop 支撑。
    let mut w = world_on_floor(500);
    w.handle(Event::Windows(vec![make_win(1, 10, target)]));
    assert!(w.request_jump(Some(1), MonoMs(200)).is_ok());
    for i in 1..=120u64 {
        w.handle(Event::Tick {
            now: MonoMs(200 + i * 16),
        });
    }
    assert_eq!(w.support(), Some(SurfaceId::WindowTop { id: 1, pid: 10 }));
    assert_eq!(win_to_foot(w.pos, &w.rect(), 1.0).y, target.y);
}

#[test]
fn inv_t8_sleep_on_window_preserves_nest_and_wakes_on_loss() {
    let win = Rect::new(0, 0, WIN_SIZE.x, WIN_SIZE.y);
    assert_eq!(home_nest(&WORK, &win).y, floor_y(&WORK, &win));

    let mut w = world_on_floor(500);
    let mut t = 100;
    let orig_nest = w.snapshot().nest;
    let high = Rect::new(400, 400, 400, 400);
    land_cat_on_window(&mut w, 5, 50, high, &mut t);
    force_world_behavior(&mut w, Behavior::Sleep, MonoMs(t));
    assert_eq!(w.behavior(), Behavior::Sleep);
    assert_eq!(w.snapshot().nest, orig_nest, "窗顶入睡不得覆写 nest");
    assert_eq!(w.tracked_window(), Some(5));

    // 窗口消失后睡猫惊醒并转 Drop。
    t += 100;
    w.handle(Event::WindowTracked {
        id: 5,
        state: None,
        now: MonoMs(t),
    });
    t += 260;
    w.handle(Event::WindowTracked {
        id: 5,
        state: None,
        now: MonoMs(t),
    });
    assert_eq!(w.behavior(), Behavior::Drop);
}

#[test]
fn inv_t9_and_t10_stability_gate_disable_switch_and_restore_drop() {
    let mut w = world_on_floor(500);
    let rect = Rect::new(400, 780, 360, 260);
    w.handle(Event::Tick { now: MonoMs(100) });
    w.handle(Event::Windows(vec![make_win(3, 30, rect)]));
    // 新出现 < 1200ms：非稳定，拖拽仍可直接落上。
    let p = w
        .terrain()
        .find_platform(SurfaceId::WindowTop { id: 3, pid: 30 }, 580)
        .expect("平台已生成");
    assert!(
        100u64.saturating_sub(p.stable_since.0) < SURFACE_STABLE_MS,
        "新出现窗口应尚未稳定"
    );
    assert!(
        1200u64.saturating_sub(p.stable_since.0) < SURFACE_STABLE_MS,
        "未满 1200ms 应尚未稳定"
    );
    assert!(
        1300u64.saturating_sub(p.stable_since.0) >= SURFACE_STABLE_MS,
        "满 1200ms 后应稳定"
    );
    let mut t = 100;
    land_cat_on_window(&mut w, 3, 30, rect, &mut t);

    // 关闭 window_terrain：窗上猫立刻 Drop 且 tracked_window 为 None。
    w.set_window_terrain(false);
    assert_eq!(w.tracked_window(), None);
    assert_eq!(w.behavior(), Behavior::Drop);

    // WanderFrequency::Off 屏蔽自主跳跃（通过 set_wander 可安全调用且不中断现有 Drop）。
    w.set_wander(WanderFrequency::Off);

    // World::restore 高空位置：自动校准为 Drop，避免滞空。
    let mut snap = w.snapshot();
    snap.pos = Point::new(500, 200);
    w.restore(snap);
    assert_eq!(w.behavior(), Behavior::Drop);
    // 落回地面后恢复 Idle。
    for i in 1..=100u64 {
        t += 16;
        w.handle(Event::Tick { now: MonoMs(t + i) });
    }
    assert_eq!(w.pos.y, floor_y(&WORK, &w.rect()));
}

#[test]
fn cross_area_resets_support_and_drops_when_airborne() {
    let left = Rect::new(0, 0, 1920, 1040);
    let right = Rect::new(1920, 0, 1920, 1040);
    let union = Rect::new(0, 0, 3840, 1040);
    let mut w = World::new(Point::new(500, 752), WIN_SIZE, left, 1);
    w.handle(Event::Layout {
        size: WIN_SIZE,
        work: union,
        areas: vec![left, right],
        head_offset: Point::new(96, 96),
        scale: 1.0,
    });
    let mut t = 100;
    land_cat_on_window(&mut w, 1, 10, Rect::new(300, 650, 400, 300), &mut t);
    // 同 DPI 跨屏拖拽到副屏空中并松手。
    w.handle(Event::DragStart {
        pos: Point::new(0, 0),
    });
    w.handle(Event::DragDelta { dx: 1800, dy: 0 });
    w.handle(Event::DragEnd);
    assert_eq!(w.terrain().area_idx(), 1);
    assert_eq!(w.behavior(), Behavior::Drop);
    for _ in 0..80 {
        t += 16;
        w.handle(Event::Tick { now: MonoMs(t) });
    }
    assert_eq!(w.support(), Some(SurfaceId::WorkFloor(1)));
}

#[test]
fn chase_cursor_on_window_edge_transitions_to_watch() {
    let mut w = world_on_floor(500);
    let mut t = 100;
    land_cat_on_window(&mut w, 1, 10, Rect::new(400, 650, 260, 300), &mut t);
    // 强行进入 ChaseCursor，光标放在窗口右侧远处。
    w.handle(Event::InputAvailable(true));
    w.handle(Event::Mouse {
        pos: Point::new(1400, 500),
        kind: MouseKind::Move,
        now: MonoMs(t),
    });
    force_world_behavior(&mut w, Behavior::ChaseCursor, MonoMs(t));
    for _ in 0..120 {
        t += 16;
        w.handle(Event::Tick { now: MonoMs(t) });
        if w.behavior() == Behavior::Watch {
            break;
        }
    }
    assert_eq!(w.behavior(), Behavior::Watch);
    let foot = win_to_foot(w.pos, &w.rect(), 1.0);
    assert!(foot.x <= 400 + 260 - 28);
}
