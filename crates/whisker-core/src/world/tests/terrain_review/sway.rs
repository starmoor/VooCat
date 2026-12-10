//! 随窗平移稳身脉冲回归测试：朝向反向倾身、DPI 归一化衰减与睡姿/捂眼/失撑清零。

use super::*;

fn tracked(pid: u32, rect: Rect) -> crate::terrain::TrackedWindow {
    crate::terrain::TrackedWindow {
        id: 1,
        pid,
        rect,
        visible: true,
        minimized: false,
        cloaked: false,
    }
}

#[test]
fn platform_sway_leans_opposite_to_window_motion_and_respects_facing() {
    let mut w = world_on_floor(500);
    let mut t = 100u64;
    let rect = Rect::new(300, 600, 400, 300);
    land_cat_on_window(&mut w, 1, 10, rect, &mut t);
    assert_eq!(w.behavior(), Behavior::Idle);
    assert!(!w.pose(MonoMs(t)).flip, "默认朝右");

    let base_pose = w.pose(MonoMs(t));
    // 窗口右移 60px：不触发 Held，朝右的猫应向屏幕左（后仰，body_tilt 减小）轻倾并微微翘尾。
    let moved_right = Rect::new(360, 600, 400, 300);
    t += 100;
    let fx = w.handle(Event::WindowTracked {
        id: 1,
        state: Some(tracked(10, moved_right)),
        now: MonoMs(t),
    });
    assert!(fx.iter().any(|e| matches!(e, Effect::MoveWindow { .. })));
    assert_eq!(w.behavior(), Behavior::Idle, "随窗平移不得触发 Held");
    assert!(w.platform_sway > 0.5);
    let sway_right = w.pose(MonoMs(t));
    assert!(
        sway_right.body_tilt < base_pose.body_tilt - 3.0,
        "窗口右移时朝右猫应向左后仰稳身: base={} after={}",
        base_pose.body_tilt,
        sway_right.body_tilt
    );
    assert!(sway_right.head_tilt < base_pose.head_tilt - 1.5);
    assert!(sway_right.tail_lift > base_pose.tail_lift + 4.0);

    // 窗口反向左移 120px：脉冲反转，朝右猫应向屏幕右（前倾，body_tilt 增大）。
    let moved_left = Rect::new(240, 600, 400, 300);
    t += 100;
    w.handle(Event::WindowTracked {
        id: 1,
        state: Some(tracked(10, moved_left)),
        now: MonoMs(t),
    });
    assert!(w.platform_sway < 0.0);
    let sway_left = w.pose(MonoMs(t));
    assert!(
        sway_left.body_tilt > base_pose.body_tilt,
        "窗口左移时朝右猫应向右前倾稳身: base={} after={}",
        base_pose.body_tilt,
        sway_left.body_tilt
    );

    // 翻转为朝左后再次右移窗口：镜像空间下向左倾对应正值 body_tilt 增量。
    w.platform_sway = 0.0;
    w.anim.face(true);
    w.behavior.facing_left = true;
    let left_base = w.pose(MonoMs(t));
    assert!(left_base.flip);
    let moved_right_again = Rect::new(300, 600, 400, 300);
    t += 100;
    w.handle(Event::WindowTracked {
        id: 1,
        state: Some(tracked(10, moved_right_again)),
        now: MonoMs(t),
    });
    let left_sway = w.pose(MonoMs(t));
    assert!(
        left_sway.body_tilt > left_base.body_tilt + 3.0,
        "朝左猫随窗右移时镜像本地倾角应为正增量: base={} after={}",
        left_base.body_tilt,
        left_sway.body_tilt
    );
}

#[test]
fn platform_sway_normalizes_by_dpi_scale_caps_and_decays_to_zero() {
    // 1.0x 下移动 40px 与 2.0x 下移动 80px 具有相同逻辑位移，应产生一致脉冲。
    let mut w1 = world_on_floor(500);
    let mut t1 = 100u64;
    land_cat_on_window(&mut w1, 1, 10, Rect::new(300, 600, 400, 300), &mut t1);
    t1 += 100;
    w1.handle(Event::WindowTracked {
        id: 1,
        state: Some(tracked(10, Rect::new(340, 600, 400, 300))),
        now: MonoMs(t1),
    });

    let work2 = Rect::new(0, 0, 3840, 2080);
    let size2 = Point::new(384, 576);
    let mut w2 = World::new(
        Point::new(1000, floor_y(&work2, &Rect::new(0, 0, size2.x, size2.y))),
        size2,
        work2,
        1,
    );
    w2.handle(Event::Layout {
        size: size2,
        work: work2,
        areas: vec![work2],
        head_offset: Point::new(258, 330),
        scale: 2.0,
    });
    let win2 = Rect::new(600, 1200, 800, 600);
    w2.handle(Event::Windows(vec![make_win(1, 10, win2)]));
    let snap2 = foot_to_win(Point::new(1000, 1200), &w2.rect(), 2.0);
    w2.handle(Event::DragStart {
        pos: Point::new(0, 0),
    });
    w2.handle(Event::DragDelta {
        dx: snap2.x - w2.pos.x,
        dy: snap2.y - w2.pos.y,
    });
    w2.handle(Event::DragEnd);
    let mut t2 = 100u64;
    for _ in 0..15 {
        t2 += 20;
        w2.handle(Event::Tick { now: MonoMs(t2) });
    }
    assert_eq!(w2.support(), Some(SurfaceId::WindowTop { id: 1, pid: 10 }));
    t2 += 100;
    w2.handle(Event::WindowTracked {
        id: 1,
        state: Some(tracked(10, Rect::new(680, 1200, 800, 600))),
        now: MonoMs(t2),
    });
    assert!(
        (w1.platform_sway - w2.platform_sway).abs() < 1e-4,
        "2x DPI 下双倍物理位移应与 1x 脉冲一致: s1={} s2={}",
        w1.platform_sway,
        w2.platform_sway
    );

    // 连续多拍拖移应被严格钳制在 1.0 上限，且随 Tick 指数衰减回零。
    let mut x = 340;
    for _ in 0..5 {
        x += 60;
        t1 += 100;
        w1.handle(Event::WindowTracked {
            id: 1,
            state: Some(tracked(10, Rect::new(x, 600, 400, 300))),
            now: MonoMs(t1),
        });
    }
    assert!(
        (w1.platform_sway - 1.0).abs() < 1e-5,
        "脉冲上限应钳制在 1.0"
    );
    assert_eq!(w1.frame_interval(), 16, "稳身结算期应保持 60fps");

    for _ in 0..60 {
        t1 += 16;
        w1.handle(Event::Tick { now: MonoMs(t1) });
    }
    assert_eq!(w1.platform_sway, 0.0, "停止拖移约 1s 后应完全归零");
}

#[test]
fn platform_sway_ignores_jitter_teleport_and_clears_on_sleep_cover_or_drop() {
    let mut w = world_on_floor(500);
    let mut t = 100u64;
    let rect = Rect::new(300, 600, 400, 300);
    land_cat_on_window(&mut w, 1, 10, rect, &mut t);

    // 1px 抖动不触发稳身脉冲。
    t += 100;
    w.handle(Event::WindowTracked {
        id: 1,
        state: Some(tracked(10, Rect::new(301, 600, 400, 300))),
        now: MonoMs(t),
    });
    assert_eq!(w.platform_sway, 0.0);

    // 超 400px 瞬移护栏触发失撑，不注入稳身脉冲。
    t += 100;
    w.handle(Event::WindowTracked {
        id: 1,
        state: Some(tracked(10, Rect::new(820, 600, 400, 300))),
        now: MonoMs(t),
    });
    assert!(w.support_lost());
    assert_eq!(w.platform_sway, 0.0);

    // 恢复后切睡眠：随窗移动不注入稳身脉冲。
    t += 100;
    w.handle(Event::WindowTracked {
        id: 1,
        state: Some(tracked(10, Rect::new(301, 600, 400, 300))),
        now: MonoMs(t),
    });
    assert!(!w.support_lost());
    force_world_behavior(&mut w, Behavior::Sleep, MonoMs(t));
    t += 100;
    w.handle(Event::WindowTracked {
        id: 1,
        state: Some(tracked(10, Rect::new(361, 600, 400, 300))),
        now: MonoMs(t),
    });
    assert_eq!(w.platform_sway, 0.0, "睡着随窗移动不应触发稳身倾身");

    // 唤醒并注入脉冲后，密码框聚焦捂眼应立刻清零脉冲。
    force_world_behavior(&mut w, Behavior::Idle, MonoMs(t));
    t += 100;
    w.handle(Event::WindowTracked {
        id: 1,
        state: Some(tracked(10, Rect::new(421, 600, 400, 300))),
        now: MonoMs(t),
    });
    assert!(w.platform_sway > 0.5);
    t += 16;
    w.handle(Event::PasswordFocus {
        focused: true,
        now: MonoMs(t),
    });
    t += 16;
    w.handle(Event::Tick { now: MonoMs(t) });
    assert_eq!(w.platform_sway, 0.0, "密码框捂眼期间应清零稳身脉冲");

    // 解除捂眼并走完偷瞄（900ms）+ 放爪（260ms）后再注入脉冲，失撑转 Drop 应清零。
    t += 16;
    w.handle(Event::PasswordFocus {
        focused: false,
        now: MonoMs(t),
    });
    for _ in 0..80 {
        t += 16;
        w.handle(Event::Tick { now: MonoMs(t) });
    }
    assert_eq!(w.cover_phase(), CoverPhase::Off);
    t += 100;
    w.handle(Event::WindowTracked {
        id: 1,
        state: Some(tracked(10, Rect::new(481, 600, 400, 300))),
        now: MonoMs(t),
    });
    assert!(w.platform_sway > 0.5);
    w.set_window_terrain(false);
    assert_eq!(w.behavior(), Behavior::Drop);
    assert_eq!(w.platform_sway, 0.0, "失撑转 Drop 时应清零稳身脉冲");
}
