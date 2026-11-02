//! 第四幕呼叫喵星的天线发光四角星与同心圆信号波纹画法。

use std::f32::consts::TAU;

use super::*;

/// 生成居中于 `(cx, cy)` 的四角星路径。
pub(super) fn four_point_star(cx: f32, cy: f32, r: f32, inner_ratio: f32) -> Option<Path> {
    let k = r * inner_ratio;
    let mut pb = PathBuilder::new();
    for (i, (dx, dy)) in [
        (0.0, -r),
        (k, -k),
        (r, 0.0),
        (k, k),
        (0.0, r),
        (-k, k),
        (-r, 0.0),
        (-k, -k),
    ]
    .into_iter()
    .enumerate()
    {
        if i == 0 {
            pb.move_to(cx + dx, cy + dy);
        } else {
            pb.line_to(cx + dx, cy + dy);
        }
    }
    pb.close();
    pb.finish()
}

/// 后腿天线脚尖的发光四角星与光晕（替代旧版罐头电话与白线）。
pub fn draw_antenna_star(
    cv: &mut Canvas,
    look: &Look,
    at: (f32, f32),
    phase: f32,
    signal: f32,
    calling: bool,
) -> Option<()> {
    let (at, phase, signal) = (
        (finite(at.0, 0.0), finite(at.1, 0.0)),
        finite(phase, 0.0),
        unit01(signal),
    );
    let strength = signal.max(if calling { 0.85 } else { 0.25 });
    let pulse = 0.86 + 0.26 * (phase * TAU).sin();
    let r = (8.5 + 3.0 * strength) * pulse;
    let col = mix(rgb(0xC5_CC_D6), rgb(0xFF_D2_4C), strength);
    let id = Transform::identity();
    for (mul, alpha) in [(1.55, 58.0), (1.10, 105.0)] {
        cv.fill(
            &circle(at, r * mul)?,
            faded(col, (alpha * (0.55 + 0.45 * strength)) as u8),
            id,
        );
    }
    cv.outlined(
        &four_point_star(at.0, at.1, r, 0.34)?,
        col,
        with_alpha(look.outline, 190),
        1.6,
        id,
    );
    cv.fill(
        &four_point_star(at.0, at.1, r * 0.48, 0.38)?,
        rgb(0xFF_FA_E0),
        id,
    );
    if calling || signal >= 0.5 {
        for (dx, dy) in [(-r * 0.95, -r * 0.85), (r * 0.95, -r * 0.75)] {
            if let Some(dot) = circle((at.0 + dx, at.1 + dy), 1.8 * pulse) {
                cv.fill(&dot, rgba(0xFF_F4_B8, 215), id);
            }
        }
    }
    Some(())
}

/// 断线的波纹：圆圈散成一圈锯齿。
fn jagged_ring(radius: f32) -> Option<Path> {
    const TEETH: usize = 12;
    let mut pb = PathBuilder::new();
    for i in 0..=TEETH {
        let angle = i as f32 / TEETH as f32 * TAU;
        let r = if i % 2 == 0 { radius } else { radius * 0.62 };
        let (x, y) = (angle.cos() * r, angle.sin() * r);
        if i == 0 {
            pb.move_to(x, y);
        } else {
            pb.line_to(x, y);
        }
    }
    pb.close();
    pb.finish()
}

/// 从 `top` 往上飘的信号波纹，三圈循环。`phase` 是循环进度，`signal` 0 是断线，1 是满格。
/// 信号不足一半时圆圈散成锯齿，颜色发灰。
pub fn draw_waves(cv: &mut Canvas, top: (f32, f32), phase: f32, signal: f32) -> Option<()> {
    let phase = finite(phase, 0.0).rem_euclid(1.0);
    let signal = unit01(signal);
    let top = (finite(top.0, 0.0), finite(top.1, 0.0));
    let color = mix(rgb(0xB9_BE_C6), rgb(0xFF_CC_4D), signal);
    for i in 0..3 {
        let p = (phase + i as f32 / 3.0).rem_euclid(1.0);
        let rise = p * 64.0;
        let radius = 5.0 + p * 22.0;
        let alpha = ((1.0 - p) * (120.0 + 135.0 * signal)) as u8;
        let ring = if signal < 0.5 {
            jagged_ring(radius)
        } else {
            circle((0.0, 0.0), radius)
        }?;
        cv.stroke(
            &ring,
            faded(color, alpha),
            2.6,
            Transform::from_translate(top.0, top.1 - rise),
        );
    }
    Some(())
}
