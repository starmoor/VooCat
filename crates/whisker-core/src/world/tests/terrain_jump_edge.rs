//! 窗口地形与跳跃边界回归测试：瞬移护栏、遮挡保留、宽限期隔离、布局复位、斜向扫描与自主门控。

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

#[test]
fn edge_clipped_window_recovers_via_fast_channel_even_with_higher_window() {
    let mut w = world_on_floor(100);
    let mut t = 100;
    let higher = Rect::new(1200, 200, 300, 300); // 在 Z 序上方但完全不重叠。
    let rect = Rect::new(100, 650, 400, 300);
    w.handle(Event::Windows(vec![
        make_win(99, 99, higher),
        make_win(1, 10, rect),
    ]));
    let target_win = foot_to_win(Point::new(300, 650), &w.rect(), 1.0);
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

    // 拖出左屏外，仅剩 10px 可见（应判 MissingOrMoved 而非 Occluded）。
    let clipped = Rect::new(-390, 650, 400, 300);
    t += 100;
    w.handle(Event::Tick { now: MonoMs(t) });
    w.handle(Event::Windows(vec![
        make_win(99, 99, higher),
        make_win(1, 10, clipped),
    ]));
    // 下一拍快通道拖回屏内（未超 400px 护栏），应能清除 MissingOrMoved 不掉落。
    t += 100;
    w.handle(Event::WindowTracked {
        id: 1,
        state: Some(tracked(1, 10, Rect::new(100, 650, 400, 300))),
        now: MonoMs(t),
    });
    t += COYOTE_LOST_MS + 100;
    w.handle(Event::Tick { now: MonoMs(t) });
    assert_eq!(w.behavior(), Behavior::Idle);
    assert_eq!(w.support(), Some(SurfaceId::WindowTop { id: 1, pid: 10 }));
}

#[test]
fn backwards_mono_ignored_and_non_finite_arc_stays_finite() {
    let mut w = world_on_floor(500);
    let mut t = 1000;
    let rect = Rect::new(350, 650, 400, 300);
    land_cat_on_window(&mut w, 1, 10, rect, &mut t);
    let before = w.pos;
    w.handle(Event::WindowTracked {
        id: 1,
        state: Some(tracked(1, 10, Rect::new(450, 650, 400, 300))),
        now: MonoMs(t - 500),
    });
    assert_eq!(w.pos, before, "倒退 MonoMs 的快通道事件必须丢弃");

    let bad = JumpArc {
        p0: Point::new(100, 200),
        p1: Point::new(200, 200),
        apex_y: 150.0,
        t1: 0.0,
        duration: -1.0,
        vx: 50.0,
        vy0: -10.0,
        g: f64::NAN,
    };
    let (sx, sy) = bad.sample(f64::NAN);
    assert!(sx.is_finite() && sy.is_finite());
    assert!(bad.vy_at(f64::INFINITY).is_finite());
}

#[test]
fn voluntary_jump_down_never_emits_dropped_and_cover_ticks_physical() {
    let mut w = world_on_floor(500);
    let mut t = 100;
    let high = Rect::new(350, 600, 400, 400);
    land_cat_on_window(&mut w, 1, 10, high, &mut t);
    assert!(w.request_jump(Some(0), MonoMs(t)).is_ok());

    let mut dropped_flavor = false;
    for _ in 0..300 {
        t += 16;
        let fx = w.handle(Event::Tick { now: MonoMs(t) });
        if fx.iter().any(|e| {
            matches!(
                e,
                Effect::Speak {
                    reason: Reason::Flavor(FlavorReason::Dropped),
                    ..
                }
            )
        }) {
            dropped_flavor = true;
        }
    }
    assert!(!dropped_flavor, "主动 JumpDown 落地不应触发 Dropped 台词");
    assert_eq!(w.support(), Some(SurfaceId::WorkFloor(0)));
    let land_fx = win_to_foot(w.pos, &w.rect(), 1.0).x;
    assert!(
        !(317..=783).contains(&land_fx),
        "跳下应走到窗缘并落到窗口外扩区间之外：land_fx={land_fx}"
    );

    // 捂眼期间物理态（Drop）仍继续推进直到落地。
    let mut w = world_on_floor(500);
    w.pos = Point::new(500, 200);
    w.behavior.start_drag(Some(MonoMs(100)));
    let rect = w.rect();
    w.behavior
        .end_drag(Some(MonoMs(100)), 0.0, rect, &w.terrain, 1.0);
    w.handle(Event::PasswordFocus {
        focused: true,
        now: MonoMs(120),
    });
    for i in 1..=80u64 {
        w.handle(Event::Tick {
            now: MonoMs(120 + i * 16),
        });
    }
    assert_eq!(w.pos.y, floor_y(&WORK, &w.rect()));
}

#[test]
fn step_actions_skips_dt_integration_on_support_lost_transition_tick() {
    let mut w = world_on_floor(500);
    let mut t = 100;
    let rect = Rect::new(350, 500, 400, 300);
    land_cat_on_window(&mut w, 1, 10, rect, &mut t);
    let start_y = w.pos.y;

    t += 100;
    w.handle(Event::WindowTracked {
        id: 1,
        state: None,
        now: MonoMs(t),
    });
    t += 100;
    w.handle(Event::WindowTracked {
        id: 1,
        state: None,
        now: MonoMs(t),
    });
    // 通过 Tick 跨越 240ms 宽限阈值（dt = 200ms）：切入 Drop 当拍不得把 200ms 重力积分掉下去。
    t += 200;
    w.handle(Event::Tick { now: MonoMs(t) });
    assert_eq!(w.behavior(), Behavior::Drop);
    assert_eq!(w.pos.y, start_y, "切入 Drop 当拍不应积分整拍 dt");
}

#[test]
fn oblique_sweep_landing_and_work_floor_fallback_and_snap_band() {
    let win = Rect::new(0, 0, 192, 288);
    let mut map = TerrainMap::new(0, WORK, win, 1.0);
    let plat = Rect::new(500, 600, 240, 200); // safe_l=528, safe_r=712
    map.rebuild(0, WORK, win, 1.0, &[make_win(1, 10, plat)], MonoMs(0));

    // 斜向下落：x 从 500 到 700，y 从 500 到 700 -> y=600 时 x_cross=600 命中平台。
    let (xc, p) = map
        .sweep_landing(Point::new(500, 500), Point::new(700, 700))
        .expect("斜向穿越应命中平台");
    assert_eq!(xc, 600);
    assert_eq!(p.id, SurfaceId::WindowTop { id: 1, pid: 10 });

    // snap_on_entry [-4, +2] 容差验证。
    assert!(map.snap_on_entry(Point::new(600, 596)).is_some());
    assert!(map.snap_on_entry(Point::new(600, 602)).is_some());
    assert!(map.snap_on_entry(Point::new(600, 595)).is_none());
    assert!(map.snap_on_entry(Point::new(600, 603)).is_none());

    // 起落已在 WorkFloor 下方：sweep 返回 None，由 Drop 调用方兜底到 WorkFloor。
    let wf_y = map.work_floor().y;
    assert!(
        map.sweep_landing(Point::new(600, wf_y + 10), Point::new(600, wf_y + 40))
            .is_none()
    );
}

#[test]
fn autonomous_jump_respects_gates_and_sleep_on_low_window_jumps_down() {
    let mut w = world_on_floor(500);
    let mut t = 100;
    let target = Rect::new(400, 780, 360, 260);
    w.handle(Event::Windows(vec![make_win(1, 10, target)]));
    t += SURFACE_STABLE_MS + 100;

    // 1. WanderFrequency::Off + 疲劳 > 75 均阻止自主跳跃。
    w.set_wander(WanderFrequency::Off);
    for _ in 0..400 {
        t += 100;
        w.handle(Event::Tick { now: MonoMs(t) });
        assert_ne!(w.behavior(), Behavior::Jump);
    }

    // 2. 低窗（可 1-hop 落回 WorkFloor）犯困时先发起 Jump(WorkFloor) 再回窝。
    let mut w = world_on_floor(500);
    let mut t = 100;
    let low = Rect::new(1500, 760, 360, 240);
    land_cat_on_window(&mut w, 7, 70, low, &mut t);
    w.stats.apply_deltas(&[Delta {
        stat: Stat::Fatigue,
        amount: 100.0,
    }]);
    let mut saw_jump_down = false;
    for _ in 0..40 {
        t += 100;
        w.handle(Event::Tick { now: MonoMs(t) });
        if w.behavior() == Behavior::Jump
            && w.behavior.jump_target() == Some(SurfaceId::WorkFloor(0))
        {
            saw_jump_down = true;
            break;
        }
    }
    assert!(saw_jump_down, "低窗犯困应优先规划跳回 WorkFloor");

    // 3. 蓄力阶段起跳窗丢失 -> 无害取消回 Idle 且不写冷却（随后仍可立刻 request_jump）。
    let mut w = world_on_floor(500);
    let mut t = 100;
    let a = Rect::new(300, 760, 300, 240);
    let b = Rect::new(660, 760, 300, 240);
    w.handle(Event::Windows(vec![make_win(1, 10, a), make_win(2, 20, b)]));
    let aw = foot_to_win(Point::new(560, 760), &w.rect(), 1.0);
    w.handle(Event::DragStart {
        pos: Point::new(0, 0),
    });
    w.handle(Event::DragDelta {
        dx: aw.x - w.pos.x,
        dy: aw.y - w.pos.y,
    });
    w.handle(Event::DragEnd);
    for _ in 0..15 {
        t += 20;
        w.handle(Event::Tick { now: MonoMs(t) });
    }
    assert!(w.request_jump(Some(2), MonoMs(t)).is_ok());
    // 走到起跳点进入 Anticipation 后撤掉起跳窗 a。
    for _ in 0..60 {
        t += 16;
        w.handle(Event::Tick { now: MonoMs(t) });
        if w.behavior.jump_phase() == Some(JumpPhase::Anticipation) {
            break;
        }
    }
    assert_eq!(w.behavior.jump_phase(), Some(JumpPhase::Anticipation));
    w.handle(Event::Windows(vec![make_win(2, 20, b)]));
    t += 16;
    w.handle(Event::Tick { now: MonoMs(t) });
    assert_eq!(w.behavior(), Behavior::Idle);
}

#[test]
fn restore_aligns_legacy_nest_y_and_taskbar_growth_mid_walk_still_sleeps() {
    let mut w = world_on_floor(300);
    let expected_y = floor_y(&WORK, &w.rect());
    let mut snap = w.snapshot();
    snap.pos = Point::new(300, expected_y - 24);
    snap.nest = Point::new(1200, expected_y - 24);
    w.restore(snap);
    assert_eq!(
        w.snapshot().nest.y,
        expected_y,
        "旧存档 nest.y 应自动对齐 floor_y"
    );

    // 犯困后应开始走回远处的窝。
    w.stats.apply_deltas(&[Delta {
        stat: Stat::Fatigue,
        amount: 100.0,
    }]);
    let mut t = 100u64;
    for _ in 0..40 {
        t += 100;
        w.handle(Event::Tick { now: MonoMs(t) });
        if w.behavior() == Behavior::Walk {
            break;
        }
    }
    assert_eq!(w.behavior(), Behavior::Walk);

    // 走回窝途中任务栏增高 60px，Walk 目标应自动夹回新地面线并最终入睡。
    let new_work = Rect::new(0, 0, 1920, 980);
    w.handle(Event::Layout {
        size: WIN_SIZE,
        work: new_work,
        areas: vec![new_work],
        head_offset: Point::new(96, 96),
        scale: 1.0,
    });
    for _ in 0..400 {
        t += 100;
        w.handle(Event::Tick { now: MonoMs(t) });
        if w.behavior() == Behavior::Sleep {
            break;
        }
    }
    assert_eq!(w.behavior(), Behavior::Sleep);
    assert_eq!(w.pos.y, floor_y(&new_work, &w.rect()));
}
