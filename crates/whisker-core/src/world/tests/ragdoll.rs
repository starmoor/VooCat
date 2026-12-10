//! `World` 骨骼惯性融合、动作中断平滑过渡与朝向约束的单元测试。

mod pounce;

use super::*;

#[test]
fn interrupting_stretch_with_pounce_blends_smoothly_without_snap() {
    let work = Rect::new(0, 0, 1920, 1040);
    let mut w = World::new(Point::new(500, 752), Point::new(192, 288), work, 42);
    // 先稳定在发呆，再切入伸懒腰并推进到伸展最深处（约 600ms）。
    w.handle(Event::Tick { now: MonoMs(0) });
    w.handle(Event::Perform {
        behavior: Behavior::Stretch,
        now: MonoMs(16),
    });
    let mut now = 16;
    for _ in 0..38 {
        now += 16;
        w.handle(Event::Tick { now: MonoMs(now) });
    }
    let mid_stretch = w.rig_pose(MonoMs(now));

    // 动作中途突然打断切换为扑（Pounce），下一帧骨架不能突兀跳变到新动作初始态。
    w.handle(Event::Perform {
        behavior: Behavior::Pounce,
        now: MonoMs(now),
    });
    now += 16;
    w.handle(Event::Tick { now: MonoMs(now) });
    let after_interrupt = w.rig_pose(MonoMs(now));
    let head_jump = (after_interrupt.head[0] - mid_stretch.head[0])
        .hypot(after_interrupt.head[1] - mid_stretch.head[1]);
    let pelvis_jump = (after_interrupt.pelvis[0] - mid_stretch.pelvis[0])
        .hypot(after_interrupt.pelvis[1] - mid_stretch.pelvis[1]);
    assert!(
        head_jump < 5.0,
        "打断切换瞬间头部不应跳变，head_jump={head_jump}"
    );
    assert!(
        pelvis_jump < 4.0,
        "打断切换瞬间骨盆不应跳变，pelvis_jump={pelvis_jump}"
    );
}

#[test]
fn dragging_cat_dangles_limbs_and_release_triggers_landing_rebound() {
    let work = Rect::new(0, 0, 1920, 1040);
    let mut w = World::new(Point::new(500, 752), Point::new(192, 288), work, 7);
    w.handle(Event::Tick { now: MonoMs(0) });
    w.handle(Event::DragStart {
        pos: Point::new(596, 900),
    });

    let mut now = 16;
    w.handle(Event::Tick { now: MonoMs(now) });
    // 连续向右加速拖动，观察悬空布娃娃垂坠与四肢惯性滞后。
    for _ in 0..10 {
        w.handle(Event::DragDelta { dx: 24, dy: -8 });
        now += 16;
        w.handle(Event::Tick { now: MonoMs(now) });
    }
    let dangling = w.rig_pose(MonoMs(now));
    assert!(
        dangling.dangle > 0.5,
        "拖拽期间应进入悬空布娃娃状态，dangle={}",
        dangling.dangle
    );

    // 松手瞬间注入落地回弹冲量，骨架仍在回弹（保持 60fps），并平滑收回到正常站姿。
    w.handle(Event::DragEnd);
    now += 16;
    w.handle(Event::Tick { now: MonoMs(now) });
    assert!(w.rig_blender.is_settling());
    for _ in 0..45 {
        now += 16;
        w.handle(Event::Tick { now: MonoMs(now) });
    }
    let landed = w.rig_pose(MonoMs(now));
    assert!(
        landed.dangle < 0.05,
        "松手一段时间后应平滑站稳，dangle={}",
        landed.dangle
    );
}

#[test]
fn mid_air_drag_release_drops_shortly_and_fades_ephemeral_ground() {
    let work = Rect::new(0, 0, 1920, 1040);
    let floor_y = work.y + work.h - 288;
    let mut w = World::new(Point::new(500, floor_y), Point::new(192, 288), work, 9);
    w.handle(Event::Tick { now: MonoMs(0) });
    w.handle(Event::DragStart {
        pos: Point::new(596, floor_y + 150),
    });
    // 拖到半空中（离地 240px）
    w.handle(Event::DragDelta { dx: 0, dy: -240 });
    let released_y = floor_y - 240;
    assert_eq!(w.pos.y, released_y);
    w.handle(Event::DragEnd);

    let mut now = 16;
    let mut saw_fall_move = false;
    let mut max_ground = 0.0f32;
    let mut max_dust = 0.0f32;
    for _ in 0..80 {
        now += 16;
        let fx = w.handle(Event::Tick { now: MonoMs(now) });
        if fx.iter().any(|e| matches!(e, Effect::MoveWindow { .. })) {
            saw_fall_move = true;
        }
        let rig = w.rig_pose(MonoMs(now));
        max_ground = max_ground.max(rig.ground_alpha);
        max_dust = max_dust.max(rig.landing_dust);
    }
    assert!(saw_fall_move, "半空松手应触发短暂坠落 MoveWindow");
    assert_eq!(w.pos.y, floor_y, "R9b 起半空松手应受重力落到当前屏地面线");
    assert!(
        max_ground > 0.5,
        "落地应显示临时地面，max_ground={max_ground}"
    );
    assert!(max_dust > 0.3, "落地应扬起灰尘，max_dust={max_dust}");

    // 再过 1.2 秒后，临时地面和灰尘应完全淡出消失
    for _ in 0..75 {
        now += 16;
        w.handle(Event::Tick { now: MonoMs(now) });
    }
    let settled = w.rig_pose(MonoMs(now));
    assert!(
        settled.ground_alpha < 0.01 && settled.landing_dust < 0.01,
        "动画结束后地面应渐渐消失，ground={}, dust={}",
        settled.ground_alpha,
        settled.landing_dust
    );

    // 贴近屏幕底边时（仅离地 15px）不应跌出工作区底边
    w.handle(Event::DragStart {
        pos: Point::new(596, w.pos.y + 150),
    });
    w.handle(Event::DragDelta {
        dx: 0,
        dy: (floor_y - 15) - w.pos.y,
    });
    assert_eq!(w.pos.y, floor_y - 15);
    w.handle(Event::DragEnd);
    for _ in 0..30 {
        now += 16;
        w.handle(Event::Tick { now: MonoMs(now) });
    }
    assert_eq!(w.pos.y, floor_y, "贴近底边松手应停在工作区底边以内");
}

#[test]
fn neck_collar_accessory_is_swappable() {
    use crate::pose::Collar;
    let work = Rect::new(0, 0, 1920, 1040);
    let mut w = World::new(Point::new(500, 752), Point::new(192, 288), work, 3);
    assert_eq!(w.collar(), Collar::FishTag);
    assert_eq!(w.rig_pose(MonoMs(0)).collar, Collar::FishTag);
    w.set_collar(Collar::Bell);
    assert_eq!(w.collar(), Collar::Bell);
    assert_eq!(w.rig_pose(MonoMs(16)).collar, Collar::Bell);
    w.set_collar(Collar::None);
    assert_eq!(w.rig_pose(MonoMs(32)).collar, Collar::None);
}

#[test]
fn grooming_cat_ignores_near_cursor_turn() {
    let mut w = World::new(
        Point::new(100, 100),
        Point::new(192, 192),
        Rect::new(0, 0, 1920, 1040),
        1,
    );
    w.handle(Event::Layout {
        size: Point::new(192, 192),
        work: Rect::new(0, 0, 1920, 1040),
        areas: vec![Rect::new(0, 0, 1920, 1040)],
        head_offset: Point::new(129, 69),
        scale: 1.0,
    });
    // 理毛作为独立主行为期间朝向锁定，光标停在左侧近处不应触发转身。
    let mut now = 100;
    w.handle(Event::Perform {
        behavior: Behavior::Groom,
        now: MonoMs(now),
    });
    w.handle(Event::Tick { now: MonoMs(now) });
    assert!(w.behavior.is_grooming());
    w.handle(Event::Cursor {
        pos: Point::new(96, 169),
        on_body: false,
    });
    for _ in 0..20 {
        now += 100;
        w.handle(Event::Tick { now: MonoMs(now) });
    }
    assert!(!w.anim.facing_left(), "舔毛期间不应跟着光标转身");
}

#[test]
fn steady_drag_produces_sustained_lag_and_sudden_stop_overshoots_then_settles() {
    let work = Rect::new(0, 0, 1920, 1040);
    let floor_y = work.y + work.h - 288;
    let mut w = World::new(Point::new(200, floor_y), Point::new(192, 288), work, 33);
    w.handle(Event::Tick { now: MonoMs(0) });
    w.handle(Event::DragStart {
        pos: Point::new(296, floor_y + 120),
    });
    // 先悬空静止站稳，记录静止垂腿参考基准。
    w.handle(Event::DragDelta { dx: 0, dy: -220 });
    let mut now = 0u64;
    for _ in 0..45 {
        now += 16;
        w.handle(Event::Tick { now: MonoMs(now) });
    }
    let rest_rig = w.rig_pose(MonoMs(now));
    let rest_paw_x = rest_rig.legs[0].paw[0];
    let rest_tail_x = rest_rig.tail[3][0];

    // 匀速向右拖拽 35 帧（~560ms）：加速度早已归零，速度拖曳分量仍应让四肢与尾巴持续向后（负 x）滞后。
    for _ in 0..35 {
        w.handle(Event::DragDelta { dx: 16, dy: 0 });
        now += 16;
        w.handle(Event::Tick { now: MonoMs(now) });
    }
    let steady_rig = w.rig_pose(MonoMs(now));
    assert!(
        steady_rig.legs[0].paw[0] < rest_paw_x - 1.5,
        "匀速右拖时前爪应持续向左后方滞后：steady={} rest={}",
        steady_rig.legs[0].paw[0],
        rest_paw_x
    );
    assert!(
        steady_rig.tail[3][0] < rest_tail_x - 2.0,
        "匀速右拖时尾尖应持续向左后方滞后：steady={} rest={}",
        steady_rig.tail[3][0],
        rest_tail_x
    );

    // 突然急停（连续 30 帧无位移）：应出现向前（正 x）过冲越过静止基准，随后回荡收敛。
    let mut max_paw_x = f32::NEG_INFINITY;
    for _ in 0..30 {
        now += 16;
        w.handle(Event::Tick { now: MonoMs(now) });
        max_paw_x = max_paw_x.max(w.rig_pose(MonoMs(now)).legs[0].paw[0]);
    }
    assert!(
        max_paw_x > rest_paw_x + 0.8,
        "急停应产生清晰向前过冲：max_paw_x={max_paw_x} rest={rest_paw_x}"
    );

    // 松手落地后正常收敛归稳。
    w.handle(Event::DragEnd);
    for _ in 0..90 {
        now += 16;
        w.handle(Event::Tick { now: MonoMs(now) });
    }
    assert_eq!(w.pos.y, floor_y);
    assert!(w.rig_pose(MonoMs(now)).dangle < 0.05);
}

#[test]
fn mid_air_release_switches_from_held_dangle_to_active_drop_balance() {
    let work = Rect::new(0, 0, 1920, 1040);
    let floor_y = work.y + work.h - 288;
    let mut w = World::new(Point::new(500, floor_y), Point::new(192, 288), work, 41);
    w.handle(Event::Tick { now: MonoMs(0) });
    w.handle(Event::DragStart {
        pos: Point::new(596, floor_y + 120),
    });
    w.handle(Event::DragDelta { dx: 0, dy: -260 });
    let mut now = 16u64;
    w.handle(Event::Tick { now: MonoMs(now) });
    assert_eq!(w.behavior(), Behavior::Held);
    assert_eq!(w.pose(MonoMs(now)).dangle, 1.0, "拎起时应保持布娃娃垂腿");

    // 松手进入 Drop 空中阶段：立刻解除 dangle，伸展四肢与摆尾找平衡，且零地面影子。
    w.handle(Event::DragEnd);
    let mut wags = Vec::new();
    for _ in 0..6 {
        now += 16;
        w.handle(Event::Tick { now: MonoMs(now) });
        if w.behavior() == Behavior::Drop && w.pos.y < floor_y {
            let p = w.pose(MonoMs(now));
            assert_eq!(p.dangle, 0.0, "松手下落瞬间应立刻解除松垮 dangle");
            assert!(
                p.leg_dx[0] > 10.0 && p.leg_dx[2] < -10.0,
                "下落期间四肢应前后外展，leg_dx={:?}",
                p.leg_dx
            );
            assert!(p.paw_spread >= 0.85, "肉垫应张开，spread={}", p.paw_spread);
            assert!(p.tail_lift >= 30.0, "尾巴应高举，tail_lift={}", p.tail_lift);
            assert_eq!(p.ground_alpha, 0.0, "下落空中阶段严禁地面影子");
            wags.push(p.tail_wag);
        }
    }
    assert!(wags.len() >= 3, "应采样到多帧下落空中姿态");
    let min_wag = wags.iter().copied().fold(f32::INFINITY, f32::min);
    let max_wag = wags.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    assert!(
        max_wag - min_wag > 15.0,
        "下落期间尾巴应主动高频摆动，wags={wags:?}"
    );
}
