//! 桌面/屏幕边缘探头（ID-37）的几何朝向、画布滑入裁切、自主抵边触发、调试回退与打断回归测试。

use super::{
    terrain_jump::{WIN_SIZE, WORK, make_win, world_on_floor},
    *,
};
use crate::{behavior::PEEK_CUT_X, geom::floor_y};

/// 逐帧推进 640ms（40 × 16ms），避开单帧 `dt` 钳制以到达探头滑入稳态（`PEEK_TUCK_MS = 520ms`）。
fn step_to_tuck_steady(w: &mut World, t: &mut u64) {
    for _ in 0..40 {
        *t += 16;
        w.handle(Event::Tick { now: MonoMs(*t) });
    }
}

#[test]
fn debug_peek_on_empty_desktop_falls_back_to_nearest_screen_edge_and_stays_in_area() {
    // 猫靠近左屏边（距 min_x=0 仅 10px <= PEEK_DEBUG_SNAP=16）：空桌面直触应立刻从左屏边探头。
    let mut w = world_on_floor(10);
    let mut t = 100u64;
    w.handle(Event::Tick { now: MonoMs(t) });
    assert!(w.debug_trigger_behavior(Behavior::Peek, MonoMs(t)).is_ok());
    assert_eq!(w.behavior(), Behavior::Peek);
    assert!(
        w.window_occluders().is_empty(),
        "屏幕边缘探头不依赖窗口遮挡矩形"
    );
    assert_eq!(
        w.tracked_window(),
        None,
        "屏幕边缘探头无需启动 100ms 窗跟踪"
    );

    // 滑入至稳态：窗口坐标严格留在工作区左缘，猫朝右探出且 body_dx 滑向 -PEEK_CUT_X。
    step_to_tuck_steady(&mut w, &mut t);
    assert_eq!(w.pos.x, WORK.x);
    let pose = w.pose(MonoMs(t));
    assert!(!pose.flip, "左屏边探头应朝右看进屏幕");
    assert!(
        (pose.body_dx + PEEK_CUT_X).abs() < 1.0,
        "左屏边稳态 body_dx 应为 -PEEK_CUT_X: {}",
        pose.body_dx
    );

    // 走完整个探头时长后自动退回并结束为 Idle，坐标仍在工作区内。
    for _ in 0..400 {
        t += 16;
        w.handle(Event::Tick { now: MonoMs(t) });
        assert!(w.pos.x >= WORK.x && w.pos.x + WIN_SIZE.x <= WORK.right());
        if w.behavior() != Behavior::Peek {
            break;
        }
    }
    assert_ne!(w.behavior(), Behavior::Peek);
    assert_eq!(w.pos.x, WORK.x);
}

#[test]
fn right_screen_edge_peek_faces_left_and_walks_there_from_center() {
    // 猫偏右（x=1300），空桌面触发探头应先走到右屏边 max_x=1728，再朝左探头。
    let mut w = world_on_floor(1300);
    let mut t = 100u64;
    w.handle(Event::Tick { now: MonoMs(t) });
    assert!(w.debug_trigger_behavior(Behavior::Peek, MonoMs(t)).is_ok());
    assert_eq!(w.behavior(), Behavior::Walk);

    let max_x = WORK.right() - WIN_SIZE.x;
    for _ in 0..600 {
        t += 16;
        w.handle(Event::Tick { now: MonoMs(t) });
        if w.behavior() == Behavior::Peek {
            break;
        }
    }
    assert_eq!(w.behavior(), Behavior::Peek, "走到右屏边后应切入探头");
    assert_eq!(w.pos.x, max_x);

    step_to_tuck_steady(&mut w, &mut t);
    let pose = w.pose(MonoMs(t));
    assert!(pose.flip, "右屏边探头应朝左看进屏幕");
    assert!(
        (pose.body_dx + PEEK_CUT_X).abs() < 1.0,
        "右屏边镜像空间下 body_dx 同样应为 -PEEK_CUT_X: {}",
        pose.body_dx
    );
}

#[test]
fn screen_edge_peek_aborts_when_window_covers_edge_and_retreats_on_fullscreen() {
    let mut w = world_on_floor(0);
    let mut t = 100u64;
    w.handle(Event::Tick { now: MonoMs(t) });
    assert!(w.debug_trigger_behavior(Behavior::Peek, MonoMs(t)).is_ok());
    assert_eq!(w.behavior(), Behavior::Peek);

    // 悬浮窗移过来盖住左屏边：下一拍应立刻结束屏幕边缘探头。
    let fy = floor_y(&WORK, &w.rect());
    let cover_left = Rect::new(0, fy - 120, 320, 360);
    w.handle(Event::Windows(vec![make_win(1, 10, cover_left)]));
    t += 16;
    w.handle(Event::Tick { now: MonoMs(t) });
    assert_ne!(
        w.behavior(),
        Behavior::Peek,
        "障碍窗盖住屏边后应安全退出探头"
    );

    // 移走障碍窗并在右屏边重新探头，进入全屏 Quiet 后应在退回时长内收起。
    w.handle(Event::Windows(vec![]));
    let max_x = WORK.right() - WIN_SIZE.x;
    w.pos = Point::new(max_x, fy);
    w.behavior.set_peek_cooldown_for_test(MonoMs(t), 0);
    assert!(w.debug_trigger_behavior(Behavior::Peek, MonoMs(t)).is_ok());
    assert_eq!(w.behavior(), Behavior::Peek);

    step_to_tuck_steady(&mut w, &mut t);
    let mut fs = make_win(2, 20, WORK);
    fs.fullscreen = true;
    w.handle(Event::Windows(vec![fs]));
    for _ in 0..40 {
        t += 16;
        w.handle(Event::Tick { now: MonoMs(t) });
        if w.behavior() != Behavior::Peek {
            break;
        }
    }
    assert_ne!(
        w.behavior(),
        Behavior::Peek,
        "全屏 Quiet 下屏幕边缘探头应在退回时长内提前退回"
    );
}

#[test]
fn wander_arriving_at_screen_edge_can_trigger_screen_edge_peek() {
    let mut triggered = false;
    for seed in 1u64..=40 {
        let win = Rect::new(0, 0, WIN_SIZE.x, WIN_SIZE.y);
        let fy = floor_y(&WORK, &win);
        let mut w = World::new(Point::new(24, fy), WIN_SIZE, WORK, seed);
        let mut t = 100u64;
        w.handle(Event::Tick { now: MonoMs(t) });
        // 发起向左地面行走并抵达左屏边。
        assert!(w.request_walk(-1, MonoMs(t)).is_ok());
        for _ in 0..80 {
            t += 16;
            w.handle(Event::Tick { now: MonoMs(t) });
            if w.behavior() == Behavior::Peek {
                assert!(w.window_occluders().is_empty());
                assert!(!w.pose(MonoMs(t)).flip, "左屏边自主探头应朝右");
                triggered = true;
                break;
            }
        }
        if triggered {
            break;
        }
    }
    assert!(triggered, "自由漫步抵达屏幕边缘应能按概率触发屏幕边缘探头");
}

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
