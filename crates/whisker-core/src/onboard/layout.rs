//! 首次开箱的纸箱落点、逃跑角落定位与三段式舔毛节律辅助函数。

use super::*;

/// 主屏底部居中（纸箱落点）。
pub fn box_home(area: Rect, size: Point) -> Point {
    let x = area
        .x
        .saturating_add(area.w.saturating_sub(size.x).max(0) / 2);
    let y = area.bottom().saturating_sub(size.y).max(area.y);
    Point::new(x, y)
}

/// 离光标最远的屏幕底角；光标未知时默认右下角。
pub fn farthest_corner(area: Rect, size: Point, cursor: Option<Point>) -> Point {
    let bottom = area.bottom().saturating_sub(size.y).max(area.y);
    let left = Point::new(area.x, bottom);
    let right = Point::new(area.right().saturating_sub(size.x).max(area.x), bottom);
    match cursor {
        Some(c) => {
            let dl = (i64::from(c.x) - (i64::from(left.x) + i64::from(size.x) / 2)).abs();
            let dr = (i64::from(c.x) - (i64::from(right.x) + i64::from(size.x) / 2)).abs();
            if dl > dr { left } else { right }
        }
        None => right,
    }
}

/// 真实猫咪竖腿舔毛节律生成器：
/// 每一舔分为“低头凑近大腿 -> 伸舌向上顺毛拉起 -> 收舌回位微停”三段，
/// `with_pause` 开启时每舔 3 下停顿半拍（眼神仍锁定大腿），避免呆板定格或舌头一直耷拉。
/// 返回 `(head_dip, head_dx, head_dy, head_tilt, tongue_out, lick_phase, leg_push, eye_open)`。
pub(crate) fn groom_lick_cycle(
    sec: f32,
    stroke_secs: f32,
    phase_offset: f32,
    with_pause: bool,
) -> (f32, f32, f32, f32, f32, f32, f32, f32) {
    let smooth = |t: f32| {
        let x = t.clamp(0.0, 1.0);
        x * x * (3.0 - 2.0 * x)
    };
    let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;

    let t_total = sec + phase_offset * stroke_secs;
    let u = if with_pause {
        let bout = stroke_secs * 3.65;
        let in_bout = t_total.rem_euclid(bout);
        if in_bout >= stroke_secs * 3.0 {
            let p = ((in_bout - stroke_secs * 3.0) / (stroke_secs * 0.65)).clamp(0.0, 1.0);
            let breathe = (p * std::f32::consts::PI).sin();
            return (
                0.78 - 0.02 * breathe,
                0.0,
                -1.5 - 0.8 * breathe,
                2.5 + 1.5 * breathe,
                0.0,
                0.0,
                0.0,
                0.66,
            );
        }
        (in_bout / stroke_secs).fract()
    } else {
        (t_total / stroke_secs).fract()
    };

    if u < 0.24 {
        // 1. 低头凑近大腿根，眼睛微眯，舌头顺势探出
        let s = smooth(u / 0.24);
        let tongue = smooth((u - 0.08) / 0.16) * 0.95;
        (
            lerp(0.78, 0.98, s),
            lerp(0.0, -5.5, s),
            lerp(-1.5, 5.0, s),
            lerp(2.5, -9.0, s),
            tongue,
            lerp(-1.2, -0.6, s),
            s * 0.35,
            lerp(0.64, 0.14, s),
        )
    } else if u < 0.62 {
        // 2. 向上顺毛舔一长下：头顺着大腿上扬，舌头贴毛上刷后利落收回，大腿轻微弹动
        let t = (u - 0.24) / 0.38;
        let s = smooth(t);
        let tongue = if t < 0.62 {
            0.95
        } else {
            lerp(0.95, 0.0, smooth((t - 0.62) / 0.38))
        };
        (
            lerp(0.98, 0.72, s),
            lerp(-5.5, 1.5, s),
            lerp(5.0, -4.5, s),
            lerp(-9.0, 6.0, s),
            tongue,
            lerp(-0.6, 1.4, s),
            0.35 + 0.65 * (t * std::f32::consts::PI).sin(),
            lerp(0.14, 0.48, s),
        )
    } else {
        // 3. 收舌回位、微微停顿，眼神仍锁定大腿准备下一舔
        let s = smooth((u - 0.62) / 0.38);
        (
            lerp(0.72, 0.78, s),
            lerp(1.5, 0.0, s),
            lerp(-4.5, -1.5, s),
            lerp(6.0, 2.5, s),
            0.0,
            0.0,
            (1.0 - s) * 0.2,
            lerp(0.48, 0.64, s),
        )
    }
}
