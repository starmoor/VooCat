//! `World` 窗口多屏夹取、点击穿透、拖拽、帧间隔、朝向与菜单退出核心单元测试。

use super::*;
use crate::stats::{Delta, Stat};

#[test]
fn a_short_screen_keeps_the_cat_on_it() {
    // 主屏 1920×1040 在左，副屏 2560×1400 在右。按并集算地面线的话，猫在主屏上游走会走到主屏下面。
    let main = Rect::new(0, 0, 1920, 1040);
    let side = Rect::new(1920, 0, 2560, 1400);
    let mut w = World::new(Point::new(1704, 724), Point::new(192, 288), main, 1);
    w.handle(Event::Layout {
        size: Point::new(192, 288),
        work: main.union(side),
        areas: vec![main, side],
        head_offset: Point::new(129, 165),
        scale: 1.0,
    });
    assert_eq!(w.area(), main);
    assert_eq!(w.work(), main.union(side));
    // 在主屏上游走一分钟，窗口的底边不出主屏的工作区。
    let mut mono = 0;
    for _ in 0..600 {
        mono += 100;
        let _ = w.handle(Event::Observe {
            now: UnixMs(mono),
            mono: MonoMs(mono),
            idle_ms: 0,
            offset_secs: 8 * 3600,
        });
        assert!(w.pos.y + 288 <= 1040, "{:?}", w.pos);
        assert!(w.pos.x >= 0, "{:?}", w.pos);
    }
    // 拖到副屏。副屏更高，窗口可以比主屏的下沿还低，但不出副屏的工作区。
    let _ = w.handle(Event::DragStart {
        pos: Point::new(1800, 800),
    });
    let _ = w.handle(Event::DragDelta { dx: 900, dy: 500 });
    let _ = w.handle(Event::DragEnd);
    assert_eq!(w.area(), side);
    assert!(w.pos.y + 288 <= 1400, "{:?}", w.pos);
    assert!(w.pos.y + 288 > 1040, "{:?}", w.pos);
    // 窝跟着搬到副屏上：留在主屏的话，回窝就是走到两块屏的缝里。搬家的判断在节拍里做。
    mono += 100;
    let _ = w.handle(Event::Observe {
        now: UnixMs(mono),
        mono: MonoMs(mono),
        idle_ms: 0,
        offset_secs: 8 * 3600,
    });
    assert!(side.contains(w.snapshot().nest), "{:?}", w.snapshot().nest);
    // 再拖回主屏下面，窗口被夹回主屏的工作区里，不会停在看不见的地方。
    let _ = w.handle(Event::DragStart {
        pos: Point::new(2700, 1300),
    });
    let _ = w.handle(Event::DragDelta { dx: -900, dy: 0 });
    let _ = w.handle(Event::DragEnd);
    assert_eq!(w.area(), main);
    assert!(w.pos.y + 288 <= 1040, "{:?}", w.pos);
}

fn world() -> World {
    World::new(
        Point::new(100, 100),
        Point::new(192, 192),
        Rect::new(0, 0, 1920, 1040),
        1,
    )
}

#[test]
fn unknown_cursor_keeps_window_clickable() {
    // 还不知道光标在哪，先保持可点，避免猫点不动。
    let mut w = world();
    let fx = w.handle(Event::Tick { now: MonoMs(0) });
    assert_eq!(fx, vec![Effect::Present]);
    assert!(!w.click_through);
}

#[test]
fn click_through_follows_cursor() {
    let mut w = world();
    // 光标在透明处，穿透打开。
    let fx = w.handle(Event::Cursor {
        pos: Point::new(110, 110),
        on_body: false,
    });
    assert_eq!(fx, vec![Effect::SetClickThrough { on: true }]);
    // 光标压在身上，穿透关闭。
    let fx = w.handle(Event::Cursor {
        pos: Point::new(200, 160),
        on_body: true,
    });
    assert_eq!(fx, vec![Effect::SetClickThrough { on: false }]);
    // 状态没变就不重复发。
    let fx = w.handle(Event::Cursor {
        pos: Point::new(201, 160),
        on_body: true,
    });
    assert!(fx.is_empty());
}

#[test]
fn drag_moves_window_and_clamps_to_work() {
    let mut w = world();
    w.handle(Event::Cursor {
        pos: Point::new(200, 160),
        on_body: true,
    });
    let fx = w.handle(Event::DragStart {
        pos: Point::new(200, 160),
    });
    assert_eq!(fx[0], Effect::CaptureMouse { on: true });
    // 拖动期间就算光标报在透明处也保持可点。
    let fx = w.handle(Event::Cursor {
        pos: Point::new(90, 90),
        on_body: false,
    });
    assert!(fx.is_empty());
    w.handle(Event::DragDelta { dx: 100, dy: -500 });
    assert_eq!(w.pos, Point::new(200, 0));
    w.handle(Event::DragDelta { dx: 5000, dy: 5000 });
    assert_eq!(w.pos, Point::new(1920 - 192, 1040 - 192));
    let fx = w.handle(Event::DragEnd);
    assert_eq!(fx, vec![Effect::CaptureMouse { on: false }]);
    // 松手后带着新位置轮询，光标在透明处，穿透恢复。
    let fx = w.handle(Event::Cursor {
        pos: Point::new(5, 5),
        on_body: false,
    });
    assert_eq!(fx, vec![Effect::SetClickThrough { on: true }]);
}

#[test]
fn unheld_drag_delta_is_ignored() {
    let mut w = world();
    assert!(w.handle(Event::DragDelta { dx: 50, dy: 50 }).is_empty());
    assert_eq!(w.pos, Point::new(100, 100));
    assert!(w.handle(Event::DragEnd).is_empty());
}

#[test]
fn drag_start_keeps_click_through_state_in_step() {
    let mut w = world();
    w.handle(Event::Cursor {
        pos: Point::new(5, 5),
        on_body: false,
    });
    assert!(w.click_through());
    w.handle(Event::DragStart {
        pos: Point::new(5, 5),
    });
    // 拖动中光标报在透明处，不该再发一次穿透效果。
    assert!(
        w.handle(Event::Cursor {
            pos: Point::new(5, 5),
            on_body: false
        })
        .is_empty()
    );
    assert_eq!(
        w.handle(Event::Tick { now: MonoMs(1) }),
        vec![Effect::Present]
    );
    assert!(!w.click_through());
}

#[test]
fn tick_waits_for_the_frame_interval() {
    let mut w = world();
    assert!(w.tick_due(None, MonoMs(0)));
    assert!(!w.tick_due(Some(MonoMs(10)), MonoMs(42)));
    assert!(w.tick_due(Some(MonoMs(10)), MonoMs(43)));
    // 眨眼期间帧间隔缩到 16（60fps）。
    let mut now = 0;
    while !w.anim.is_blinking() {
        w.handle(Event::Tick { now: MonoMs(now) });
        now += 100;
    }
    assert!(!w.tick_due(Some(MonoMs(now)), MonoMs(now + 15)));
    assert!(w.tick_due(Some(MonoMs(now)), MonoMs(now + 16)));
}

fn advance_ticks(w: &mut World, now: &mut u64, steps: u64, dt_ms: u64) {
    for _ in 0..steps {
        *now += dt_ms;
        w.handle(Event::Tick { now: MonoMs(*now) });
    }
}

#[test]
fn head_center_follows_facing() {
    let mut w = world();
    w.handle(Event::Layout {
        size: Point::new(192, 192),
        work: Rect::new(0, 0, 1920, 1040),
        areas: vec![Rect::new(0, 0, 1920, 1040)],
        head_offset: Point::new(129, 69),
        scale: 1.0,
    });
    assert_eq!(w.head_center(), Point::new(229, 169));
    let mut now = 0;
    w.handle(Event::Tick { now: MonoMs(now) });
    // 光标远在左边，只动眼睛不转身，头中心保持原位。
    w.handle(Event::Cursor {
        pos: Point::new(-500, 169),
        on_body: false,
    });
    advance_ticks(&mut w, &mut now, 20, 100);
    assert_eq!(w.head_center(), Point::new(229, 169));
    // 光标停在左侧近处（对称中心 196 左偏 100）满 1.2s 后转身朝左，头镜像到另一侧。
    w.handle(Event::Cursor {
        pos: Point::new(96, 169),
        on_body: false,
    });
    advance_ticks(&mut w, &mut now, 12, 100);
    assert_eq!(w.head_center(), Point::new(163, 169));
    // 移到右侧近处，走完 1.5s 冷却与 1.2s 停留后转回朝右。
    w.handle(Event::Cursor {
        pos: Point::new(296, 169),
        on_body: false,
    });
    advance_ticks(&mut w, &mut now, 27, 100);
    // 累计已满 5.9s，Idle 自动切为坐姿，头中心随之落在右侧坐姿基准。
    let stand = crate::pose::HEAD_CENTER;
    let sit = crate::pose::BodyMode::Sit.head_center();
    assert_eq!(w.pose(MonoMs(now)).mode, crate::pose::BodyMode::Sit);
    assert_eq!(
        w.head_center(),
        Point::new(
            229 + (sit.0 - stand.0) as i32,
            169 + (sit.1 - stand.1) as i32
        )
    );
}

#[test]
fn tick_presents_and_wake_is_bounded() {
    let mut w = world();
    let fx = w.handle(Event::Tick { now: MonoMs(0) });
    assert_eq!(fx, vec![Effect::Present]);
    // 光标不在附近时，醒着待机帧间隔 33 与轮询 80 取更早的 33。
    assert_eq!(w.ms_until_wake(MonoMs(0), MonoMs(0)), 33);
    w.handle(Event::Cursor {
        pos: Point::new(150, 150),
        on_body: false,
    });
    assert_eq!(w.ms_until_wake(MonoMs(0), MonoMs(0)), 16);
    // 快到帧点了就只睡到帧点，过了帧点立刻醒，不会退化成每毫秒醒一次。
    assert_eq!(w.ms_until_wake(MonoMs(0), MonoMs(20)), 13);
    assert_eq!(w.ms_until_wake(MonoMs(0), MonoMs(33)), 1);
    assert_eq!(w.ms_until_wake(MonoMs(0), MonoMs(40)), 1);
}

#[test]
fn idle_cat_turns_to_the_cursor_and_a_walking_cat_keeps_its_heading() {
    let mut w = world();
    w.handle(Event::Layout {
        size: Point::new(192, 192),
        work: Rect::new(0, 0, 1920, 1040),
        areas: vec![Rect::new(0, 0, 1920, 1040)],
        head_offset: Point::new(129, 69),
        scale: 1.0,
    });
    let mut now = 0;
    w.handle(Event::Tick { now: MonoMs(now) });
    // 光标远在左边：发呆的猫不转身。
    w.handle(Event::Cursor {
        pos: Point::new(-500, 169),
        on_body: false,
    });
    advance_ticks(&mut w, &mut now, 15, 100);
    assert!(!w.pose(MonoMs(now)).flip, "远处光标不应让猫转身");
    // 光标移到左侧近处，停留满 1.2s 后才跟着转身。
    w.handle(Event::Cursor {
        pos: Point::new(96, 169),
        on_body: false,
    });
    advance_ticks(&mut w, &mut now, 11, 100);
    assert!(!w.pose(MonoMs(now)).flip, "停留未满阈值不应转身");
    advance_ticks(&mut w, &mut now, 1, 100);
    assert!(w.pose(MonoMs(now)).flip, "近处停留满阈值后应转身");
    assert_eq!(w.head_center(), Point::new(100 + 192 - 129, 100 + 69));
    // 犯困回窝，窝在左边。走动的朝向归行为层，光标停在右侧近处也不转身。
    w.behavior.nest = Point::new(0, 0);
    w.stats.apply_deltas(&[Delta {
        stat: Stat::Fatigue,
        amount: 80.0,
    }]);
    for _ in 0..20 {
        now += 100;
        w.handle(Event::Observe {
            now: UnixMs(now),
            mono: MonoMs(now),
            idle_ms: 0,
            offset_secs: 8 * 3600,
        });
        if w.behavior() == Behavior::Walk {
            break;
        }
    }
    assert_eq!(w.behavior(), Behavior::Walk);
    w.handle(Event::Cursor {
        pos: Point::new(296, 169),
        on_body: false,
    });
    w.handle(Event::Tick {
        now: MonoMs(now + 100),
    });
    assert!(w.pose(MonoMs(now + 100)).flip, "走动时不跟光标转身");
    assert!(w.anim.facing_left());
    assert_eq!(w.head_center().x, w.pos.x + 192 - 129);
    // 走进窝里睡下，保持着走进来的方向，光标停在右侧近处也不翻身。
    // 头一拍心思说了句早上好，话挂在头上的时候猫不睡，要等它说完。
    let mut mono = now + 100;
    while w.behavior() != Behavior::Sleep && mono < now + 20_000 {
        mono += 83;
        w.handle(Event::Observe {
            now: UnixMs(mono),
            mono: MonoMs(mono),
            idle_ms: 0,
            offset_secs: 8 * 3600,
        });
        w.handle(Event::Tick { now: MonoMs(mono) });
    }
    assert_eq!(w.behavior(), Behavior::Sleep);
    assert!(w.pose(MonoMs(mono)).flip, "睡着了不跟光标翻身");
    assert!(w.anim.facing_left());
}

#[test]
fn menu_quit_and_layout() {
    let mut w = world();
    let fx = w.handle(Event::Menu {
        item: MENU_QUIT,
        now: MonoMs(0),
    });
    assert!(fx.iter().any(|e| matches!(e, Effect::Present)));
    assert!(w.is_departing());
    assert!(!w.is_done());
    // 二次点击退出立即跳过关门演出。
    let fx2 = w.handle(Event::Menu {
        item: MENU_QUIT,
        now: MonoMs(50),
    });
    assert!(fx2.iter().any(|e| matches!(e, Effect::Quit { code: 0 })));
    assert!(w.is_done());

    // 正常推进超过 1.35s 自动完成退出。
    let mut w_tick = world();
    w_tick.handle(Event::Menu {
        item: MENU_QUIT,
        now: MonoMs(0),
    });
    let mut quit_emitted = false;
    for step in 1..=90 {
        let out = w_tick.handle(Event::Tick {
            now: MonoMs(step * 16),
        });
        if out.iter().any(|e| matches!(e, Effect::Quit { code: 0 })) {
            quit_emitted = true;
            break;
        }
    }
    assert!(quit_emitted && w_tick.is_done());
    let mut w = world();
    w.handle(Event::Layout {
        size: Point::new(384, 384),
        work: Rect::new(0, 0, 300, 300),
        areas: vec![Rect::new(0, 0, 300, 300)],
        head_offset: Point::new(192, 96),
        scale: 1.0,
    });
    // 工作区比窗口小，贴左上角。
    assert_eq!(w.pos, Point::new(0, 0));
    assert_eq!(w.head_center(), Point::new(192, 96));
}
