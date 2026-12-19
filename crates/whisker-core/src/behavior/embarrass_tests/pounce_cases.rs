//! 扑击命中、扑空尴尬与全屏/密码框抑制歪头（`HeadTilt`）回归测试。

use crate::{
    apps::Category,
    geom::{Point, Rect, floor_y},
    perceive::{Perception, WindowInfo},
    terrain::TerrainMap,
    time::MonoMs,
};

use super::super::{Behavior, BehaviorState, MicroId, physical::POUNCE_HIT_RADIUS as HIT_RADIUS};
use super::base_ctx;

fn run_pounce(
    offset: Option<(i32, i32)>,
    scale: f32,
    expired: bool,
    preset_embarrassed: bool,
    setup_p: impl FnOnce(&mut Perception, Rect),
) -> (bool, Option<MonoMs>, Option<MicroId>) {
    let work = Rect::new(0, 0, 1920, 1040);
    let size = Rect::new(0, 0, (192.0 * scale) as i32, (288.0 * scale) as i32);
    let fy = floor_y(&work, &size);
    let mut win = Rect::new(400, fy, size.w, size.h);
    let terrain = TerrainMap::new(0, work, size, scale);
    let mut p = Perception::default();
    setup_p(&mut p, work);
    let mut b = BehaviorState::new(Point::new(400, fy), 17);
    let mut init = base_ctx(&p, &terrain, work, win);
    init.scale = scale;
    b.force_behavior_for_test(Behavior::Pounce, MonoMs(100), &init);
    if preset_embarrassed {
        b.last_embarrassed_at = Some(MonoMs(50));
    }
    let mut now = 100u64;
    while b.current == Behavior::Pounce {
        let dt = if expired { 10_000 } else { 50 };
        now += dt;
        p.cursor =
            offset.map(|(dx, dy)| Point::new(win.x + win.w / 2 + dx, win.y + win.h / 2 + dy));
        let mut ctx = base_ctx(&p, &terrain, work, win);
        ctx.scale = scale;
        let out = b.tick(MonoMs(now), dt, &ctx);
        if let Some(pos) = out.move_to {
            win.x = pos.x;
            win.y = pos.y;
        }
    }
    assert_eq!(b.current, Behavior::Idle);
    (
        b.recent_embarrassed(MonoMs(now)),
        b.last_embarrassed_at,
        b.micros.detail_slot.map(|m| m.id),
    )
}

#[test]
fn pounce_hit_clears_embarrassed_and_skips_head_tilt() {
    let r1 = HIT_RADIUS as i32;
    let r15 = (HIT_RADIUS * 1.5) as i32;
    for (offset, scale, expired) in [
        (Some((r1, 0)), 1.0, false),
        (Some((r15 - 2, 0)), 1.5, false),
        (Some((r1, 0)), 1.0, true),
    ] {
        let (emb, ts, micro) = run_pounce(offset, scale, expired, true, |_, _| {});
        assert!(!emb && ts.is_none(), "scale={scale} expired={expired}");
        assert_ne!(micro, Some(MicroId::HeadTilt));
    }
}

#[test]
fn pounce_miss_sets_embarrassed_and_triggers_head_tilt() {
    let r1 = HIT_RADIUS as i32;
    let r15 = (HIT_RADIUS * 1.5) as i32;
    for (offset, scale, expired) in [
        (Some((r1 + 1, 0)), 1.0, false),
        (Some((r15 + 1, 0)), 1.5, false),
        (None, 1.0, false),
        (Some((r1 + 1, 0)), 1.0, true),
        (None, 1.0, true),
    ] {
        let (emb, _, micro) = run_pounce(offset, scale, expired, false, |_, _| {});
        assert!(emb, "offset={offset:?} scale={scale} expired={expired}");
        assert_eq!(micro, Some(MicroId::HeadTilt));
    }
}

#[test]
fn pounce_miss_suppresses_head_tilt_when_fullscreen_or_password() {
    let (emb_fs, _, micro_fs) = run_pounce(None, 1.0, false, false, |p, work| {
        p.windows.push(WindowInfo {
            id: 1,
            pid: 1,
            rect: work,
            title: String::new(),
            app: String::new(),
            category: Category::Other,
            minimized: false,
            fullscreen: true,
        });
    });
    assert!(emb_fs);
    assert_ne!(micro_fs, Some(MicroId::HeadTilt));

    let (emb_pw, _, micro_pw) = run_pounce(None, 1.0, false, false, |p, _| p.password_focus = true);
    assert!(emb_pw);
    assert_ne!(micro_pw, Some(MicroId::HeadTilt));
}
