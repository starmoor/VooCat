//! 几何：整数像素的点与矩形。内核与平台层共用的纯数据，坐标都是屏幕物理像素。

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

impl Point {
    pub const fn new(x: i32, y: i32) -> Point {
        Point { x, y }
    }
}

/// 把外部传入的缩放系数规范到安全正值区间，避免 `NaN`/零值或超大值导致除零与溢出。
pub fn safe_scale(scale: f32) -> f32 {
    if scale.is_finite() && scale > 0.0 {
        scale.clamp(0.25, 16.0)
    } else {
        1.0
    }
}

/// 猫的脚踩的那条线，对应窗口左上角的纵坐标。
pub fn floor_y(work: &Rect, window: &Rect) -> i32 {
    work.bottom().saturating_sub(window.h).max(work.y)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Rect {
        Rect { x, y, w, h }
    }

    pub fn right(&self) -> i32 {
        self.x.saturating_add(self.w)
    }

    pub fn bottom(&self) -> i32 {
        self.y.saturating_add(self.h)
    }

    pub fn contains(&self, p: Point) -> bool {
        p.x >= self.x && p.x < self.right() && p.y >= self.y && p.y < self.bottom()
    }

    pub fn center(&self) -> Point {
        Point::new(
            self.x.saturating_add(self.w / 2),
            self.y.saturating_add(self.h / 2),
        )
    }

    /// 点到矩形的距离平方。点在矩形里是 0。
    pub fn edge_distance_sq(&self, p: Point) -> i64 {
        // 相减先放宽到 i64，平方用 i128 算完再夹回 i64，坐标取到极值也不溢出。
        let dx = (i64::from(self.x) - i64::from(p.x))
            .max(i64::from(p.x) - i64::from(self.right()))
            .max(0);
        let dy = (i64::from(self.y) - i64::from(p.y))
            .max(i64::from(p.y) - i64::from(self.bottom()))
            .max(0);
        let d2 = i128::from(dx) * i128::from(dx) + i128::from(dy) * i128::from(dy);
        d2.min(i128::from(i64::MAX)) as i64
    }

    /// 两个矩形的外接矩形。
    pub fn union(self, other: Rect) -> Rect {
        let x = self.x.min(other.x);
        let y = self.y.min(other.y);
        Rect::new(
            x,
            y,
            self.right().max(other.right()).saturating_sub(x),
            self.bottom().max(other.bottom()).saturating_sub(y),
        )
    }

    /// 四周各外扩 `margin`。负数是内缩。
    pub fn inflated(&self, margin: i32) -> Rect {
        Rect {
            x: self.x.saturating_sub(margin),
            y: self.y.saturating_sub(margin),
            w: self.w.saturating_add(margin.saturating_mul(2)),
            h: self.h.saturating_add(margin.saturating_mul(2)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rect_basics() {
        let r = Rect::new(10, 20, 100, 50);
        assert_eq!((r.right(), r.bottom()), (110, 70));
        assert!(r.contains(Point::new(109, 69)));
        assert!(!r.contains(Point::new(110, 69)));
        assert_eq!(r.center(), Point::new(60, 45));
        let big = r.inflated(10);
        assert_eq!((big.x, big.y, big.w, big.h), (0, 10, 120, 70));
        let small = r.inflated(-10);
        assert_eq!((small.x, small.y, small.w, small.h), (20, 30, 80, 30));
        assert_eq!(r.edge_distance_sq(Point::new(50, 50)), 0);
        assert_eq!(r.edge_distance_sq(Point::new(0, 20)), 100);
        assert_eq!(r.edge_distance_sq(Point::new(130, 90)), 800);
        // 坐标取到极值时只放宽不溢出。
        let edge = Rect::new(i32::MAX, i32::MIN, 1, 1);
        assert_eq!(
            edge.edge_distance_sq(Point::new(i32::MIN, i32::MAX)),
            i64::MAX
        );
        assert_eq!(
            edge.inflated(i32::MAX),
            Rect::new(0, i32::MIN, i32::MAX, i32::MAX)
        );
        assert_eq!(edge.center(), Point::new(i32::MAX, i32::MIN));
    }
}
