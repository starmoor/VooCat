//! 第一幕包裹窜出物理子模块：起跳速度解算、低平弧线积分、边界钳制与落地缓冲。

use crate::{
    geom::{Point, Rect},
    sound::SoundCue,
    terrain::FALL_G,
};

use super::{DART_LANDING_MS, DartState, PackageTick, farthest_corner};

/// 窜出起跳竖直初速度（逻辑像素/秒，低平快弧线）与最大水平/下落速度。
const DART_LAUNCH_VY: f32 = -520.0;
const DART_MAX_VX: f32 = 1500.0;
const MAX_FALL_VY: f32 = 1400.0;

pub(super) fn launch_dart(
    box_pos: Point,
    floor_y: i32,
    cursor: Option<Point>,
    area: Rect,
    size: Point,
    scale: f32,
    out: &mut PackageTick,
) -> DartState {
    let target = farthest_corner(area, size, cursor);
    let vy0 = DART_LAUNCH_VY * scale;
    let t_air = (2.0 * (-vy0) / (FALL_G * scale)).max(0.25);
    let dx = (target.x - box_pos.x) as f32;
    let vx = (dx / t_air).clamp(-DART_MAX_VX * scale, DART_MAX_VX * scale);
    out.facing_left = Some(target.x < box_pos.x);
    out.sound = Some((SoundCue::Pounce, 0.82));
    DartState {
        x: box_pos.x as f32,
        y: floor_y as f32,
        vx,
        vy: vy0,
        floor_y,
        target_x: target.x,
        landing_ms: None,
        elapsed_ms: 0,
    }
}

pub(super) fn step_dart(
    dart: &mut DartState,
    dt: u64,
    area: Rect,
    size: Point,
    scale: f32,
    out: &mut PackageTick,
) {
    let min_x = area.x;
    let max_x = area.right().saturating_sub(size.x).max(area.x);
    let min_y = area.y;
    let floor_y = area.bottom().saturating_sub(size.y).max(area.y);
    dart.elapsed_ms = dart.elapsed_ms.saturating_add(dt);
    dart.floor_y = floor_y;
    if let Some(ms) = dart.landing_ms.as_mut() {
        *ms = ms.saturating_add(dt);
        if *ms >= DART_LANDING_MS {
            out.enter_flee = true;
        }
        return;
    }
    let phys_dt = (dt as f32 / 1000.0).min(0.25);
    dart.vy = (dart.vy + FALL_G * scale * phys_dt).clamp(-MAX_FALL_VY * scale, MAX_FALL_VY * scale);
    let next_x = (dart.x + dart.vx * phys_dt).clamp(min_x as f32, max_x as f32);
    if (next_x <= min_x as f32 && dart.vx < 0.0) || (next_x >= max_x as f32 && dart.vx > 0.0) {
        dart.vx = 0.0;
    }
    let mut next_y = dart.y + dart.vy * phys_dt;
    if next_y < min_y as f32 {
        next_y = min_y as f32;
        if dart.vy < 0.0 {
            dart.vy = 0.0;
        }
    }
    dart.x = next_x;
    if dart.vy >= 0.0 && next_y >= floor_y as f32 {
        dart.y = floor_y as f32;
        dart.vx = 0.0;
        dart.vy = 0.0;
        dart.landing_ms = Some(0);
        out.sound = Some((SoundCue::Land, 0.68));
    } else {
        dart.y = next_y;
    }
    out.pos = Some(Point::new(dart.x.round() as i32, dart.y.round() as i32));
}
