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
        Point::new(self.x + self.w / 2, self.y + self.h / 2)
    }

    /// 点到矩形的距离平方。点在矩形里是 0。
    pub fn edge_distance_sq(&self, p: Point) -> i64 {
        let dx = (self.x - p.x).max(p.x - self.right()).max(0) as i64;
        let dy = (self.y - p.y).max(p.y - self.bottom()).max(0) as i64;
        dx * dx + dy * dy
    }

    /// 四周各外扩 `margin`。负数是内缩。
    pub fn inflated(&self, margin: i32) -> Rect {
        Rect {
            x: self.x - margin,
            y: self.y - margin,
            w: self.w.saturating_add(2 * margin),
            h: self.h.saturating_add(2 * margin),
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
    }
}
