//! 首次开箱的纸箱落点与逃跑角落定位。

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
