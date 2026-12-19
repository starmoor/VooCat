//! `World` 骨骼惯性融合、动作中断平滑过渡与朝向约束的单元测试。

mod drag_physics;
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
