//! 窗口句柄复用防护、瞬移拦截、遮挡原因隔离与随窗平移/缩窄回归测试。

use super::*;

#[test]
fn inv_t5_hwnd_reuse_teleport_guard_and_occlusion_isolation() {
    let rect = Rect::new(300, 650, 400, 300);

    // 1. 同 id 不同 pid -> 连续 2 次且 >= 240ms 转 Drop。
    let mut w = world_on_floor(500);
    let mut t = 100;
    land_cat_on_window(&mut w, 7, 100, rect, &mut t);
    assert_eq!(w.tracked_window(), Some(7));
    t += 100;
    w.handle(Event::WindowTracked {
        id: 7,
        state: Some(tracked(7, 999, rect)),
        now: MonoMs(t),
    });
    assert_eq!(w.behavior(), Behavior::Idle, "单次丢失不应立刻掉落");
    t += 100;
    w.handle(Event::WindowTracked {
        id: 7,
        state: Some(tracked(7, 999, rect)),
        now: MonoMs(t),
    });
    assert_eq!(w.behavior(), Behavior::Idle, "未满 240ms 不应掉落");
    t += COYOTE_LOST_MS;
    w.handle(Event::Tick { now: MonoMs(t) });
    assert_eq!(w.behavior(), Behavior::Drop);

    // 2. 慢通道瞬移 > 400px 后紧接快通道不应把猫瞬移拖走。
    let mut w = world_on_floor(500);
    let mut t = 100;
    land_cat_on_window(&mut w, 8, 100, rect, &mut t);
    let before_pos = w.pos;
    let far = Rect::new(1100, 650, 400, 300);
    t += 50;
    w.handle(Event::Tick { now: MonoMs(t) });
    w.handle(Event::Windows(vec![make_win(8, 100, far)]));
    assert_eq!(w.pos, before_pos, "慢通道瞬移不得拖走猫");
    t += 100;
    w.handle(Event::WindowTracked {
        id: 8,
        state: Some(tracked(8, 100, far)),
        now: MonoMs(t),
    });
    assert_eq!(w.pos, before_pos, "紧接快通道不得把猫瞬移拖走");
    t += 200;
    w.handle(Event::Tick { now: MonoMs(t) });
    assert_eq!(w.behavior(), Behavior::Drop);

    // 3. 遮挡原因隔离：慢通道判定 Occluded 后，快通道不能清除 Occluded。
    let mut w = world_on_floor(500);
    let mut t = 100;
    land_cat_on_window(&mut w, 9, 100, rect, &mut t);
    let occluder = Rect::new(200, 400, 700, 500);
    t += 100;
    w.handle(Event::Tick { now: MonoMs(t) });
    w.handle(Event::Windows(vec![
        make_win(99, 200, occluder),
        make_win(9, 100, rect),
    ]));
    assert_eq!(w.behavior(), Behavior::Idle);
    // 快通道持续上报原窗可见（哪怕侧移出 occluder 区域），不得清除 Occluded。
    t += 100;
    w.handle(Event::WindowTracked {
        id: 9,
        state: Some(tracked(9, 100, Rect::new(650, 650, 400, 300))),
        now: MonoMs(t),
    });
    assert!(w.take_terrain_recheck(), "遮挡下移动应标记慢通道复核");
    t += 200;
    w.handle(Event::WindowTracked {
        id: 9,
        state: Some(tracked(9, 100, rect)),
        now: MonoMs(t),
    });
    w.handle(Event::Tick {
        now: MonoMs(t + 20),
    });
    assert_eq!(w.behavior(), Behavior::Drop, "快通道不得清零 Occluded 宽限");
}

#[test]
fn inv_t6_window_follow_and_narrowing() {
    let mut w = world_on_floor(500);
    let mut t = 100;
    let rect = Rect::new(300, 650, 400, 300);
    land_cat_on_window(&mut w, 1, 10, rect, &mut t);
    let pos0 = w.pos;

    // 常规平移 <= 400px：猫随窗平移且不进 Held。
    t += 100;
    let moved = Rect::new(420, 610, 400, 300);
    w.handle(Event::WindowTracked {
        id: 1,
        state: Some(tracked(1, 10, moved)),
        now: MonoMs(t),
    });
    assert_eq!(w.pos, Point::new(pos0.x + 120, pos0.y - 40));
    assert_ne!(w.behavior(), Behavior::Held);

    // 缩窄但仍宽于 FOOT_HALF_W*2 + MIN_WALK_SPAN = 96px：猫贴紧安全边不掉落。
    t += 100;
    let narrow = Rect::new(420, 610, 120, 300);
    w.handle(Event::WindowTracked {
        id: 1,
        state: Some(tracked(1, 10, narrow)),
        now: MonoMs(t),
    });
    let foot = win_to_foot(w.pos, &w.rect(), 1.0);
    assert!(foot.x <= narrow.x + narrow.w - 28 && foot.x >= narrow.x + 28);
    assert_eq!(w.behavior(), Behavior::Idle);

    // 缩窄过小（< 96px）：连续 2 次且 >= 240ms 转 Drop。
    let tiny = Rect::new(420, 610, 60, 300);
    t += 100;
    w.handle(Event::WindowTracked {
        id: 1,
        state: Some(tracked(1, 10, tiny)),
        now: MonoMs(t),
    });
    t += 260;
    w.handle(Event::WindowTracked {
        id: 1,
        state: Some(tracked(1, 10, tiny)),
        now: MonoMs(t),
    });
    assert_eq!(w.behavior(), Behavior::Drop);
}
