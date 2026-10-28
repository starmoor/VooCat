//! 屏幕左右边缘探头与窗边探头的渲染像素包围盒镜像对称回归测试。

use whisker_core::{
    behavior::Behavior,
    event::Event,
    geom::{Point, Rect},
    time::MonoMs,
    world::World,
};
use whisker_render::{cat::Look, scene};

const WORK: Rect = Rect {
    x: 0,
    y: 0,
    w: 1920,
    h: 1040,
};

fn build_world(work: Rect, x: i32, scale: f32) -> World {
    let size = Point::new(
        (192.0 * scale).round() as i32,
        (288.0 * scale).round() as i32,
    );
    let y = work.y + work.h - size.y;
    let mut w = World::new(Point::new(x, y), size, work, 7);
    w.handle(Event::Layout {
        size,
        work,
        areas: vec![work],
        head_offset: Point::new(
            (129.0 * scale).round() as i32,
            (165.0 * scale).round() as i32,
        ),
        scale,
    });
    w
}

fn steady_peek_bounds(work: Rect, left: bool, scale: f32) -> ((i32, i32, i32, i32), i32) {
    let win_w = (192.0 * scale).round() as i32;
    let x = if left { work.x } else { work.right() - win_w };
    let mut w = build_world(work, x, scale);
    let mut t = 100u64;
    w.handle(Event::Tick { now: MonoMs(t) });
    w.debug_trigger_behavior(Behavior::Peek, MonoMs(t))
        .expect("trigger screen-edge peek");
    assert_eq!(w.behavior(), Behavior::Peek);
    for _ in 0..80 {
        t += 16;
        w.handle(Event::Tick { now: MonoMs(t) });
    }
    let rig = w.rig_pose(MonoMs(t));
    let occs = w.window_occluders();
    assert!(occs.is_empty());
    let rendered = scene::render_rig_with_onboard_and_occluders(
        &rig,
        &Look::orange(),
        None,
        None,
        None,
        scale,
        &occs,
    )
    .expect("render scene");
    let width = rendered.frame.width as i32;
    let bounds = rendered
        .frame
        .opaque_bounds()
        .expect("non-empty peek frame");
    (bounds, width)
}

#[test]
fn screen_edge_peek_clips_left_and_right_half_body_symmetrically() {
    let cases = [
        (WORK, 1.0f32),
        (WORK, 1.25),
        (WORK, 1.5),
        (WORK, 1.75),
        (WORK, 2.0),
        (Rect::new(100, 0, 1820, 1040), 1.0),
        (Rect::new(-1920, 0, 1920, 1040), 1.0),
    ];
    for (work, scale) in cases {
        let ((ll, lt, lr, lb), wl) = steady_peek_bounds(work, true, scale);
        let ((rl, rt, rr, rb), wr) = steady_peek_bounds(work, false, scale);
        assert_eq!(wl, wr);
        assert_eq!(
            ll, 0,
            "scale={scale} work={work:?}: 左屏边探头应紧贴 x=0 裁切半身"
        );
        assert_eq!(
            rr,
            wr - 1,
            "scale={scale} work={work:?}: 右屏边探头应紧贴画布右缘裁切半身"
        );
        assert_eq!(
            rl,
            wr - 1 - lr,
            "scale={scale} work={work:?}: 左右露出宽度应镜像一致 L=({ll}..={lr}) R=({rl}..={rr})"
        );
        assert!(lr < wl / 2, "scale={scale}: 左屏边应隐藏超过半身");
        assert_eq!((lt, lb), (rt, rb), "scale={scale}: 纵向包围盒应完全一致");
    }
}
