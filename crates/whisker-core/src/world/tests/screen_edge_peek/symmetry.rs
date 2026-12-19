//! 屏幕边缘探头跨缩放、跨原点与左右对称性回归测试。

use super::*;

fn scaled_world(work: Rect, areas: Vec<Rect>, x: i32, scale: f32) -> World {
    let size = Point::new(
        (192.0 * scale).round() as i32,
        (288.0 * scale).round() as i32,
    );
    let fy = floor_y(&work, &Rect::new(x, 0, size.x, size.y));
    let mut w = World::new(Point::new(x, fy), size, work, 11);
    w.handle(Event::Layout {
        size,
        work,
        areas,
        head_offset: Point::new(
            (129.0 * scale).round() as i32,
            (165.0 * scale).round() as i32,
        ),
        scale,
    });
    w
}

#[test]
fn left_and_right_screen_edge_peek_are_symmetric_across_scales_and_origins() {
    let cases = [
        (WORK, vec![WORK], 1.0f32),
        (WORK, vec![WORK], 1.25),
        (WORK, vec![WORK], 1.5),
        (WORK, vec![WORK], 1.75),
        (WORK, vec![WORK], 2.0),
        (
            Rect::new(100, 0, 1820, 1040),
            vec![Rect::new(100, 0, 1820, 1040)],
            1.0,
        ),
        (
            Rect::new(-1920, 0, 1920, 1040),
            vec![Rect::new(-1920, 0, 1920, 1040)],
            1.0,
        ),
        (WORK, vec![Rect::new(-1920, 0, 1920, 1040), WORK], 1.0),
    ];
    for (work, areas, scale) in cases {
        let win_w = (192.0 * scale).round() as i32;
        let min_x = work.x;
        let max_x = work.right() - win_w;
        let mut wl = scaled_world(work, areas.clone(), min_x, scale);
        let mut wr = scaled_world(work, areas, max_x, scale);
        let (mut tl, mut tr) = (100u64, 100u64);
        wl.handle(Event::Tick { now: MonoMs(tl) });
        wr.handle(Event::Tick { now: MonoMs(tr) });
        wl.debug_trigger_behavior(Behavior::Peek, MonoMs(tl))
            .unwrap();
        wr.debug_trigger_behavior(Behavior::Peek, MonoMs(tr))
            .unwrap();

        // 逐帧滑入期间左右 body_dx 完全一致且朝向严格相反。
        for _ in 0..40 {
            tl += 16;
            tr += 16;
            wl.handle(Event::Tick { now: MonoMs(tl) });
            wr.handle(Event::Tick { now: MonoMs(tr) });
            let pl = wl.pose(MonoMs(tl));
            let pr = wr.pose(MonoMs(tr));
            assert!(!pl.flip && pr.flip, "scale={scale}, work={work:?}");
            assert!(
                (pl.body_dx - pr.body_dx).abs() < 1e-4,
                "scale={scale}: L={} vs R={}",
                pl.body_dx,
                pr.body_dx
            );
        }
        assert_eq!(wl.pos.x, min_x);
        assert_eq!(wr.pos.x, max_x);
        assert!((wl.pose(MonoMs(tl)).body_dx + PEEK_CUT_X).abs() < 1.0);
        assert!(wl.window_occluders().is_empty() && wr.window_occluders().is_empty());
    }
}

#[test]
fn left_and_right_walk_cursor_and_flush_window_behave_symmetrically() {
    let max_x = WORK.right() - WIN_SIZE.x;
    let mut wl = world_on_floor(WORK.x + 40);
    let mut wr = world_on_floor(max_x - 40);
    let (mut tl, mut tr) = (100u64, 100u64);
    wl.handle(Event::Tick { now: MonoMs(tl) });
    wr.handle(Event::Tick { now: MonoMs(tr) });
    wl.debug_trigger_behavior(Behavior::Peek, MonoMs(tl))
        .unwrap();
    wr.debug_trigger_behavior(Behavior::Peek, MonoMs(tr))
        .unwrap();
    for _ in 0..200 {
        tl += 16;
        tr += 16;
        wl.handle(Event::Tick { now: MonoMs(tl) });
        wr.handle(Event::Tick { now: MonoMs(tr) });
        if wl.behavior() == Behavior::Peek && wr.behavior() == Behavior::Peek {
            break;
        }
    }
    assert_eq!(wl.behavior(), Behavior::Peek);
    assert_eq!(wr.behavior(), Behavior::Peek);
    step_to_tuck_steady(&mut wl, &mut tl);
    step_to_tuck_steady(&mut wr, &mut tr);
    // 光标贴近屏边外侧/内侧均不应翻转探头朝向。
    for cx in [0, 500, 1420, 1919] {
        wl.handle(Event::Cursor {
            pos: Point::new(cx, 800),
            on_body: false,
        });
        wr.handle(Event::Cursor {
            pos: Point::new(1919 - cx, 800),
            on_body: false,
        });
        assert!(!wl.pose(MonoMs(tl)).flip);
        assert!(wr.pose(MonoMs(tr)).flip);
    }

    // 紧贴左/右屏边的遮挡窗应被对称拒绝（均不会在被盖住的屏边直接探头）。
    let fy = floor_y(&WORK, &wl.rect());
    let mut bl = world_on_floor(WORK.x);
    let mut br = world_on_floor(max_x);
    bl.handle(Event::Windows(vec![make_win(
        1,
        10,
        Rect::new(0, fy - 120, 600, 360),
    )]));
    br.handle(Event::Windows(vec![make_win(
        2,
        20,
        Rect::new(1320, fy - 120, 600, 360),
    )]));
    bl.handle(Event::Tick { now: MonoMs(100) });
    br.handle(Event::Tick { now: MonoMs(100) });
    let _ = bl.debug_trigger_behavior(Behavior::Peek, MonoMs(100));
    let _ = br.debug_trigger_behavior(Behavior::Peek, MonoMs(100));
    assert_ne!(bl.behavior(), Behavior::Peek);
    assert_ne!(br.behavior(), Behavior::Peek);
}
