//! 常用矢量路径构造（椭圆、圆角矩形、圆角三角形）与支点几何变换。

use tiny_skia::Transform;

/// 椭圆，用左右上下四条边界定。
pub fn oval(l: f32, t: f32, r: f32, b: f32) -> Option<tiny_skia::Path> {
    tiny_skia::PathBuilder::from_oval(tiny_skia::Rect::from_ltrb(l, t, r, b)?)
}

/// 圆角矩形。宽或高不是正数时返回 None。
pub fn rounded_rect(l: f32, t: f32, r: f32, b: f32, radius: f32) -> Option<tiny_skia::Path> {
    if !(l.is_finite() && t.is_finite() && r.is_finite() && b.is_finite() && r > l && b > t) {
        return None;
    }
    // clamp 的下界不能大于上界，否则会 panic，所以先各自取最值再合；非有限圆角按 0 处理。
    let safe_r = if radius.is_finite() { radius } else { 0.0 };
    let rad = safe_r.max(0.0).min((r - l) / 2.0).min((b - t) / 2.0);
    let mut pb = tiny_skia::PathBuilder::new();
    pb.move_to(l + rad, t);
    pb.line_to(r - rad, t);
    pb.quad_to(r, t, r, t + rad);
    pb.line_to(r, b - rad);
    pb.quad_to(r, b, r - rad, b);
    pb.line_to(l + rad, b);
    pb.quad_to(l, b, l, b - rad);
    pb.line_to(l, t + rad);
    pb.quad_to(l, t, l + rad, t);
    pb.close();
    pb.finish()
}

/// 尖角磨圆的三角形：底边两端 `a`、`b`，顶点 `tip`。
pub fn rounded_tri(
    a: (f32, f32),
    b: (f32, f32),
    tip: (f32, f32),
    round: f32,
) -> Option<tiny_skia::Path> {
    let safe_round = if round.is_finite() {
        round.max(0.0)
    } else {
        0.0
    };
    // 在离顶点还剩 round 的位置停下，用二次曲线绕过尖角。
    let shorten = |from: (f32, f32), to: (f32, f32)| -> (f32, f32) {
        let (dx, dy) = (to.0 - from.0, to.1 - from.1);
        let len = (dx * dx + dy * dy).sqrt();
        if !len.is_finite() || len <= f32::EPSILON {
            return to;
        }
        let cut = safe_round.min(len / 2.0);
        (to.0 - dx / len * cut, to.1 - dy / len * cut)
    };
    let n1 = shorten(a, tip);
    let n2 = shorten(b, tip);
    let mut pb = tiny_skia::PathBuilder::new();
    pb.move_to(a.0, a.1);
    pb.line_to(n1.0, n1.1);
    pb.quad_to(tip.0, tip.1, n2.0, n2.1);
    pb.line_to(b.0, b.1);
    pb.close();
    pb.finish()
}

/// 绕支点旋转的变换，角度单位是度。
pub fn rotate_about(pivot: (f32, f32), degrees: f32) -> Transform {
    Transform::from_translate(-pivot.0, -pivot.1)
        .post_rotate(degrees)
        .post_translate(pivot.0, pivot.1)
}

/// 绕支点纵向缩放的变换。
pub fn squash_about(pivot: (f32, f32), sy: f32) -> Transform {
    Transform::from_translate(-pivot.0, -pivot.1)
        .post_scale(1.0, sy)
        .post_translate(pivot.0, pivot.1)
}
