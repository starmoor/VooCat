//! 匀速拖拽惯性滞后、急停过冲回稳与半空松手主动平衡切换回归测试。

use super::*;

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
