//! 窗口地形、双速随窗跟踪、跳跃抛物线与下落吸附的不变量测试（INV-T2、INV-T4..INV-T10 内核侧）。

use super::*;
use crate::{
    apps::Category,
    behavior::{JumpPhase, WanderFrequency, home_nest},
    geom::floor_y,
    perceive::WindowInfo,
    terrain::{
        COYOTE_LOST_MS, SURFACE_STABLE_MS, SurfaceId, TrackedWindow, foot_off_y, foot_to_win,
        solve_parabola, win_to_foot,
    },
};

pub(super) const WORK: Rect = Rect {
    x: 0,
    y: 0,
    w: 1920,
    h: 1040,
};
pub(super) const WIN_SIZE: Point = Point { x: 192, y: 288 };

pub(super) fn make_win(id: u64, pid: u32, rect: Rect) -> WindowInfo {
    WindowInfo {
        id,
        pid,
        rect,
        title: format!("Win-{id}"),
        app: "editor.exe".into(),
        category: Category::Other,
        minimized: false,
        fullscreen: false,
    }
}

pub(super) fn tracked(id: u64, pid: u32, rect: Rect) -> TrackedWindow {
    TrackedWindow {
        id,
        pid,
        rect,
        visible: true,
        minimized: false,
        cloaked: false,
    }
}

pub(super) fn force_world_behavior(w: &mut World, behavior: Behavior, now: MonoMs) {
    let ctx = BehaviorContext {
        perception: &w.perception,
        needs: w.stats.needs(),
        personality: w.personality,
        age_months: 12.0,
        window: w.rect(),
        work: w.area(),
        scale: w.scale,
        peers: &w.peers,
        terrain: &w.terrain,
        support: w.support,
        window_terrain: w.window_terrain,
        do_not_disturb: w.do_not_disturb,
        dnd_span: w.dnd_blank_span(),
        jump_envelope: crate::terrain::JumpEnvelope::DEV_FIXED,
        max_jump_hops: crate::terrain::MAX_JUMP_HOPS,
        action_weights: crate::behavior::ActionWeights::DEV_FIXED,
        use_fixed_action_weights: crate::behavior::USE_FIXED_DEV_WEIGHTS,
        window_pass_mode: crate::behavior::WindowPassMode::Block,
        allow_pass_without_exit: false,
        affect: crate::affect::Affect::default(),
    };
    w.behavior.force_behavior_for_test(behavior, now, &ctx);
}

pub(super) fn world_on_floor(x: i32) -> World {
    let win = Rect::new(x, 0, WIN_SIZE.x, WIN_SIZE.y);
    let fy = floor_y(&WORK, &win);
    let mut w = World::new(Point::new(x, fy), WIN_SIZE, WORK, 42);
    w.handle(Event::Tick { now: MonoMs(100) });
    w
}

/// 通过拖拽松手把猫直接落到窗口顶边 `win_rect` 中心并推进到落地缓冲结束（或保持站立）。
pub(super) fn land_cat_on_window(w: &mut World, id: u64, pid: u32, win_rect: Rect, t: &mut u64) {
    w.handle(Event::Windows(vec![make_win(id, pid, win_rect)]));
    let target_foot = Point::new(win_rect.x + win_rect.w / 2, win_rect.y);
    let target_win = foot_to_win(target_foot, &w.rect(), 1.0);
    w.handle(Event::DragStart {
        pos: Point::new(0, 0),
    });
    w.handle(Event::DragDelta {
        dx: target_win.x - w.pos.x,
        dy: target_win.y - w.pos.y,
    });
    w.handle(Event::DragEnd);
    assert_eq!(w.support(), Some(SurfaceId::WindowTop { id, pid }));
    // 走完 180ms 落地缓冲回到 Idle，保持站立于窗顶。
    for _ in 0..15 {
        *t += 20;
        w.handle(Event::Tick { now: MonoMs(*t) });
    }
    assert_eq!(w.support(), Some(SurfaceId::WindowTop { id, pid }));
    assert_eq!(w.behavior(), Behavior::Idle);
}

#[test]
fn inv_t2_parabola_hits_exact_apex_and_target_across_scales() {
    let scales = [0.5_f32, 1.0, 1.25, 1.5, 2.0, 3.0];
    let cases = [
        // (p0_dx, p0_y, p1_dx, p1_y)（逻辑像素，area.y = 0）
        (0.0_f32, 800.0_f32, 40.0_f32, 760.0_f32), // 常规短上跳（t_raw ≈ 0.455s）
        (0.0, 800.0, 180.0, 620.0),                // 中跳上跳
        (0.0, 800.0, 260.0, 520.0),                // 大上跳
        (0.0, 600.0, 200.0, 600.0),                // 等高跨跳
        (0.0, 400.0, 320.0, 920.0),                // 长下跳（接近/命中 T_max）
        (0.0, 246.0, 100.0, 262.0),                // 贴顶窗向下跨跳（h1 = 0, h2 = 16）
        (0.0, 246.0, 120.0, 600.0),                // 贴顶窗大下跳（h1 = 0）
        (200.0, 700.0, -50.0, 550.0),              // 向左上跳
    ];
    let mut hit_min = false;
    let mut hit_max = false;
    for s in scales {
        let min_apex = f64::from(foot_off_y(s));
        for &(x0, y0, x1, y1) in &cases {
            let p0 = Point::new((x0 * s).round() as i32, (y0 * s).round() as i32);
            let p1 = Point::new((x1 * s).round() as i32, (y1 * s).round() as i32);
            let arc = solve_parabola(p0, p1, 0, s)
                .unwrap_or_else(|| panic!("scale={s} ({p0:?} -> {p1:?}) 应有解"));
            assert!(arc.duration >= 0.22 - 1e-12 && arc.duration <= 0.85 + 1e-12);
            assert!(
                arc.apex_y >= min_apex - 1e-9,
                "scale={s} apex={}",
                arc.apex_y
            );
            let (ax, ay) = arc.sample(arc.t1);
            let (ex, ey) = arc.sample(arc.duration);
            assert!(ax.is_finite() && ay.is_finite() && ex.is_finite() && ey.is_finite());
            assert!(
                (ay - arc.apex_y).abs() < 1e-3,
                "scale={s} ({p0:?}->{p1:?}) ay={ay} apex={}",
                arc.apex_y
            );
            assert!(
                (ex - f64::from(p1.x)).abs() < 1e-3 && (ey - f64::from(p1.y)).abs() < 1e-3,
                "scale={s} ({p0:?}->{p1:?}) end=({ex},{ey}) p1={p1:?}"
            );
            if (arc.duration - 0.22).abs() < 1e-12 {
                hit_min = true;
            }
            if (arc.duration - 0.85).abs() < 1e-12 {
                hit_max = true;
            }
            if (f64::from(p0.y) - arc.apex_y).abs() < 1e-12 {
                assert!(arc.vy_at(0.0).abs() < 1e-9, "h1 == 0 时 vy(0) 应为 0");
            }
            assert!(arc.vy_at(0.0).is_finite());
            assert!(arc.vy_at(arc.t1).abs() < 1e-3);
        }
        // 贴顶窗（h1 = 0）平跳或上跳必须被淘汰。
        let top = foot_off_y(s);
        assert!(solve_parabola(Point::new(0, top), Point::new(80, top), 0, s).is_none());
        assert!(solve_parabola(Point::new(0, top), Point::new(80, top - 10), 0, s).is_none());
    }
    assert!(hit_min, "应覆盖 T_min = 0.22 钳制分支");
    assert!(hit_max, "应覆盖 T_max = 0.85 钳制分支");
}

#[test]
fn inv_t4_high_speed_drop_sweeps_highest_platform_without_tunneling() {
    let mut w = world_on_floor(500);
    let high = Rect::new(400, 620, 400, 300);
    let low = Rect::new(400, 780, 400, 200);
    w.handle(Event::Windows(vec![
        make_win(1, 10, high),
        make_win(2, 20, low),
    ]));
    // 放到 high 上方，赋予极高初速度 MAX_FALL_VY = 1400 与单步 dt = 250ms（单拍下落 > 350px，跨过 high 与 low）。
    let start_foot = Point::new(600, 560);
    let start_win = foot_to_win(start_foot, &w.rect(), 1.0);
    w.pos = start_win;
    w.behavior.start_drag(Some(MonoMs(200)));
    let rect = w.rect();
    w.behavior
        .end_drag(Some(MonoMs(200)), 0.0, rect, &w.terrain, 1.0);
    w.behavior.set_drop_velocity_for_test(0.0, 1400.0);
    w.handle(Event::Tick { now: MonoMs(450) });
    assert_eq!(w.support(), Some(SurfaceId::WindowTop { id: 1, pid: 10 }));
    let landed_foot = win_to_foot(w.pos, &w.rect(), 1.0);
    assert_eq!(landed_foot.y, high.y);
}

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
