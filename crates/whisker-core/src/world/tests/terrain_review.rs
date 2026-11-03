//! Part 6 全体审查回归测试：宽限期行走冻结、下落缓冲复位、初始/开箱支撑校准、边界助跑与隐私菜单静音。

use super::{
    terrain_jump::{
        WIN_SIZE, WORK, force_world_behavior, land_cat_on_window, make_win, world_on_floor,
    },
    *,
};
use crate::{
    gaze::CoverPhase,
    geom::floor_y,
    terrain::{COYOTE_LOST_MS, SurfaceId, foot_to_win, win_to_foot},
};

#[test]
fn walk_grace_period_freezes_without_overwriting_target_and_resumes() {
    let mut w = world_on_floor(500);
    let mut t = 100u64;
    let win_a = Rect::new(200, 600, 600, 300); // safe_l=228, safe_r=772
    let win_b = Rect::new(840, 460, 260, 300); // safe_l=868, dx=96, up=140
    land_cat_on_window(&mut w, 1, 10, win_a, &mut t);
    w.handle(Event::Windows(vec![
        make_win(1, 10, win_a),
        make_win(2, 20, win_b),
    ]));
    let start_x = w.pos.x;
    assert!(w.request_jump(Some(2), MonoMs(t)).is_ok());
    assert_eq!(w.behavior(), Behavior::Walk);
    for _ in 0..8 {
        t += 16;
        w.handle(Event::Tick { now: MonoMs(t) });
    }
    assert!(w.pos.x > start_x, "应已开始向右助跑");
    assert_eq!(w.behavior(), Behavior::Walk);

    // 慢通道移走 win_a 一次进入宽限期：原地冻结、保持 Walk 且不得覆写目标误判抵达。
    let frozen = w.pos;
    w.handle(Event::Windows(vec![make_win(2, 20, win_b)]));
    assert!(w.support_lost());
    for _ in 0..4 {
        t += 16;
        w.handle(Event::Tick { now: MonoMs(t) });
        assert_eq!(w.behavior(), Behavior::Walk, "宽限期内不得误判 arrived");
        assert_eq!(w.pos, frozen, "宽限期内 Walk 应原地冻结");
    }

    // 宽限期内 win_a 恢复后，继续朝原目标助跑并最终跳上 win_b。
    w.handle(Event::Windows(vec![
        make_win(1, 10, win_a),
        make_win(2, 20, win_b),
    ]));
    assert!(!w.support_lost());
    let mut moved_again = false;
    for _ in 0..500 {
        t += 16;
        w.handle(Event::Tick { now: MonoMs(t) });
        if w.pos.x > frozen.x {
            moved_again = true;
        }
        if w.support() == Some(SurfaceId::WindowTop { id: 2, pid: 20 }) {
            break;
        }
    }
    assert!(moved_again, "支撑恢复后应继续朝原目标前进");
    assert_eq!(w.support(), Some(SurfaceId::WindowTop { id: 2, pid: 20 }));
}

#[test]
fn drop_landing_buffer_re_drops_on_layout_change_and_clears_stale_windows() {
    let mut w = world_on_floor(500);
    let win = Rect::new(300, 600, 400, 300);
    w.handle(Event::Windows(vec![make_win(1, 10, win)]));
    let target_win = foot_to_win(Point::new(500, 600), &w.rect(), 1.0);
    w.handle(Event::DragStart {
        pos: Point::new(0, 0),
    });
    w.handle(Event::DragDelta {
        dx: target_win.x - w.pos.x,
        dy: target_win.y - w.pos.y,
    });
    w.handle(Event::DragEnd);
    assert_eq!(w.behavior(), Behavior::Drop);
    assert!(w.behavior.requires_support(), "应处于 180ms 落地缓冲期");
    assert_eq!(w.support(), Some(SurfaceId::WindowTop { id: 1, pid: 10 }));

    // 落地缓冲期发生布局/DPI 变更：清空旧窗顶快照避免误吸回，并重新进入空中 Drop。
    let new_work = Rect::new(0, 0, 1920, 1000);
    w.handle(Event::Layout {
        size: WIN_SIZE,
        work: new_work,
        areas: vec![new_work],
        head_offset: Point::new(96, 96),
        scale: 1.0,
    });
    assert!(w.terrain().platforms().len() == 1 && w.terrain().platforms()[0].id.is_work_floor());
    assert!(w.take_terrain_recheck());
    assert_eq!(w.behavior(), Behavior::Drop);
    assert!(
        !w.behavior.requires_support(),
        "落地缓冲期复位后应重进空中下落"
    );
    assert_eq!(w.support(), None);

    let mut t = 100u64;
    for _ in 0..120 {
        t += 16;
        w.handle(Event::Tick { now: MonoMs(t) });
    }
    assert_eq!(w.pos.y, floor_y(&new_work, &w.rect()));
    assert_eq!(w.support(), Some(SurfaceId::WorkFloor(0)));
}

#[test]
fn world_new_binds_work_floor_and_onboard_finish_calibrates_support() {
    let win = Rect::new(500, 0, WIN_SIZE.x, WIN_SIZE.y);
    let fy = floor_y(&WORK, &win);
    let mut w = World::new(Point::new(500, fy), WIN_SIZE, WORK, 1);
    assert_eq!(w.support(), Some(SurfaceId::WorkFloor(0)));

    // 任务栏缩短（工作区变高）时应立刻进入空中 Drop。
    let taller = Rect::new(0, 0, 1920, 1080);
    w.handle(Event::Layout {
        size: WIN_SIZE,
        work: taller,
        areas: vec![taller],
        head_offset: Point::new(96, 96),
        scale: 1.0,
    });
    assert_eq!(w.behavior(), Behavior::Drop);
    assert!(!w.behavior.requires_support());

    // 开箱在半空结束时校准为 Drop，落地后恢复支撑；在地面结束时直接绑定 WorkFloor。
    let mut w2 = world_on_floor(500);
    w2.handle(Event::OnboardStart {
        act: OnboardAct::Settle,
        replay: true,
        name: String::new(),
        now: MonoMs(200),
    });
    assert_eq!(w2.support(), None);
    w2.pos = Point::new(500, 200);
    w2.apply_onboard_step(
        OnboardStep {
            finished: true,
            ..Default::default()
        },
        MonoMs(0),
    );
    assert_eq!(w2.behavior(), Behavior::Drop);
    assert!(!w2.behavior.requires_support());
    let mut t = 200u64;
    for _ in 0..120 {
        t += 16;
        w2.handle(Event::Tick { now: MonoMs(t) });
    }
    assert_eq!(w2.support(), Some(SurfaceId::WorkFloor(0)));

    let mut w3 = world_on_floor(500);
    w3.handle(Event::OnboardStart {
        act: OnboardAct::Settle,
        replay: true,
        name: String::new(),
        now: MonoMs(200),
    });
    w3.pos = Point::new(500, fy);
    w3.apply_onboard_step(
        OnboardStep {
            finished: true,
            ..Default::default()
        },
        MonoMs(0),
    );
    assert_eq!(w3.support(), Some(SurfaceId::WorkFloor(0)));
}

#[test]
fn boundary_dx_jump_within_approach_tol_forces_approach_and_lands() {
    let mut w = world_on_floor(500);
    let mut t = 100u64;
    let win_a = Rect::new(200, 760, 300, 240); // safe_l=228, safe_r=472
    let win_b = Rect::new(704, 620, 300, 240); // safe_l=732, dx=260 == JUMP_UP_MAX_DX
    w.handle(Event::Windows(vec![
        make_win(1, 10, win_a),
        make_win(2, 20, win_b),
    ]));
    // 站到距 takeoff_x=472 仅 4px（<= JUMP_APPROACH_TOL=6），但实际 dx=264 > 260。
    let pos_win = foot_to_win(Point::new(468, 760), &w.rect(), 1.0);
    w.handle(Event::DragStart {
        pos: Point::new(0, 0),
    });
    w.handle(Event::DragDelta {
        dx: pos_win.x - w.pos.x,
        dy: pos_win.y - w.pos.y,
    });
    w.handle(Event::DragEnd);
    for _ in 0..15 {
        t += 20;
        w.handle(Event::Tick { now: MonoMs(t) });
    }
    assert_eq!(win_to_foot(w.pos, &w.rect(), 1.0).x, 468);

    assert!(w.request_jump(Some(2), MonoMs(t)).is_ok());
    assert_eq!(
        w.behavior(),
        Behavior::Walk,
        "边界 dx 即使在 6px 容差内也应强制助跑"
    );
    for _ in 0..160 {
        t += 16;
        w.handle(Event::Tick { now: MonoMs(t) });
        if w.support() == Some(SurfaceId::WindowTop { id: 2, pid: 20 }) {
            break;
        }
    }
    assert_eq!(w.support(), Some(SurfaceId::WindowTop { id: 2, pid: 20 }));
}

#[test]
fn same_mono_fast_and_slow_miss_counts_once() {
    let mut w = world_on_floor(500);
    let mut t = 100u64;
    let rect = Rect::new(300, 600, 400, 300);
    land_cat_on_window(&mut w, 1, 10, rect, &mut t);

    t += 100;
    w.handle(Event::Tick { now: MonoMs(t) });
    w.handle(Event::WindowTracked {
        id: 1,
        state: None,
        now: MonoMs(t),
    });
    w.handle(Event::Windows(vec![]));
    assert!(w.support_lost());
    assert_eq!(w.behavior(), Behavior::Idle);

    // 同一 mono 的快慢双通道丢失只计 1 次；跨过 240ms 仅靠 Tick 不应掉落。
    t += COYOTE_LOST_MS + 100;
    w.handle(Event::Tick { now: MonoMs(t) });
    assert_eq!(w.behavior(), Behavior::Idle);

    // 第二个不同 mono 的丢失观测到达后立刻切入 Drop。
    w.handle(Event::WindowTracked {
        id: 1,
        state: None,
        now: MonoMs(t),
    });
    assert_eq!(w.behavior(), Behavior::Drop);
}

#[test]
fn menu_action_during_password_focus_wakes_silently_and_covers_immediately() {
    let mut w = world_on_floor(500);
    let t = 100u64;
    force_world_behavior(&mut w, Behavior::Sleep, MonoMs(t));
    w.handle(Event::PasswordFocus {
        focused: true,
        now: MonoMs(t + 50),
    });
    assert_eq!(w.behavior(), Behavior::Sleep);
    assert_eq!(w.cover_phase(), CoverPhase::Off);

    // B-P2-3: 隐私门控早于 wake_behavior，密码框聚焦期间菜单照料不得唤醒睡猫或说话。
    let fx = w.handle(Event::Menu {
        item: 0,
        now: MonoMs(t + 100),
    });
    assert_eq!(
        w.behavior(),
        Behavior::Sleep,
        "隐私门控期间菜单不得唤醒睡猫"
    );
    assert!(
        !fx.iter().any(|e| matches!(e, Effect::Speak { .. })),
        "密码框聚焦期间菜单动作不得发出 Speak: {fx:?}"
    );
    assert_eq!(w.cover_phase(), CoverPhase::Off);

    // 已清醒状态下在密码框聚焦期间点选菜单，同样静音并保持捂眼。
    w.wake_behavior(MonoMs(t + 120));
    let fx_awake = w.handle(Event::Menu {
        item: 0,
        now: MonoMs(t + 140),
    });
    assert!(!fx_awake.iter().any(|e| matches!(e, Effect::Speak { .. })));
    assert_eq!(w.cover_phase(), CoverPhase::Covering);
}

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
