//! 开箱道具共用基础几何、颜色混合辅助与包裹状态参数。

use tiny_skia::{Color, Path, PathBuilder, Transform};

use crate::{
    canvas::Canvas,
    cat::{LINE, Look, with_alpha},
};

/// 猫的脚底线，与 `cat` 的地面线一致。
pub(super) const GROUND: f32 = 150.0;

/// 不是有限数的参数换回默认值。路径沾上一个 NaN 就拼不出来，整帧是空的。
pub(super) fn finite(value: f32, default: f32) -> f32 {
    if value.is_finite() { value } else { default }
}

/// 收进 0 到 1。
pub(super) fn unit01(value: f32) -> f32 {
    finite(value, 0.0).clamp(0.0, 1.0)
}

/// 从一点到另一点的直线。
pub(super) fn line(from: (f32, f32), to: (f32, f32)) -> Option<Path> {
    let mut pb = PathBuilder::new();
    pb.move_to(from.0, from.1);
    pb.line_to(to.0, to.1);
    pb.finish()
}

pub(super) fn circle(at: (f32, f32), radius: f32) -> Option<Path> {
    PathBuilder::from_circle(at.0, at.1, radius)
}

/// 两种颜色按 `k` 掺，不透明。两边都是合法颜色，掺出来的一定合法，兜底只是不让类型上多一层。
pub(super) fn mix(a: Color, b: Color, k: f32) -> Color {
    let lerp = |x: f32, y: f32| x + (y - x) * k;
    Color::from_rgba(
        lerp(a.red(), b.red()),
        lerp(a.green(), b.green()),
        lerp(a.blue(), b.blue()),
        1.0,
    )
    .unwrap_or(a)
}

/// 同一个颜色换一个透明度。
pub(super) fn faded(color: Color, alpha: u8) -> Color {
    with_alpha(color, alpha)
}

/// 先用描边色描一圈粗的，再用本色盖一层细的，一根有轮廓的线。绳与尾巴用。
pub(super) fn cord(
    cv: &mut Canvas,
    path: &Path,
    color: Color,
    look: &Look,
    width: f32,
    t: Transform,
) {
    cv.stroke(path, look.outline, width + LINE, t);
    cv.stroke(path, color, width, t);
}

/// 包裹此刻的样子。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Package {
    /// 离地高度，逻辑像素。落下时从大往小变，落地后是 0。
    pub lift: f32,
    /// 落地一瞬的压扁，1 是原样。
    pub squash: f32,
    /// 左右晃动的角度，度。
    pub tilt: f32,
    /// 盖子打开的程度，0 关着，1 全开。
    pub open: f32,
    /// 落地扬起的灰的浓度，0 没有，1 最浓。
    pub dust: f32,
}

impl Default for Package {
    fn default() -> Self {
        Package {
            lift: 0.0,
            squash: 1.0,
            tilt: 0.0,
            open: 0.0,
            dust: 0.0,
        }
    }
}

impl Package {
    pub(super) fn tidied(self) -> Package {
        Package {
            lift: finite(self.lift, 0.0).clamp(0.0, 240.0),
            squash: finite(self.squash, 1.0).clamp(0.6, 1.3),
            tilt: finite(self.tilt, 0.0).clamp(-20.0, 20.0),
            open: unit01(self.open),
            dust: unit01(self.dust),
        }
    }
}
