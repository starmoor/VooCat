//! 自主跳跃门控、低窗犯困下跳与存档地面线对齐回归测试。

use super::*;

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
