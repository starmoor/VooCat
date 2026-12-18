//! `World` 窗口多屏夹取、点击穿透、拖拽、帧间隔、朝向与菜单退出核心单元测试。

use super::*;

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

fn advance_ticks(w: &mut World, now: &mut u64, steps: u64, dt_ms: u64) {
    for _ in 0..steps {
        *now += dt_ms;
        w.handle(Event::Tick { now: MonoMs(*now) });
    }
}

mod timing_and_facing;
