//! 2.5D 转身耳廓四边形表示：支持由耳廓规格构造、镜像、插值、枢轴与路径生成。

use tiny_skia::{Path, PathBuilder};
use whisker_core::pose::HEAD_CENTER;

use super::super::super::head::{EarSpec, midpoint};
use super::lerp;

const HEAD_MIRROR_X: f32 = HEAD_CENTER.0 * 2.0;

#[derive(Clone, Copy)]
pub(in super::super) struct EarQuad {
    outer_base: (f32, f32),
    outer_mid: (f32, f32),
    tip: (f32, f32),
    inner_mid: (f32, f32),
    inner_base: (f32, f32),
}

impl EarQuad {
    pub(in super::super) fn from_spec((a, b, tip, outward): EarSpec, a_is_outer: bool) -> Self {
        let mid_a = (
            (a.0 + tip.0) * 0.5 + outward * 4.5,
            (a.1 + tip.1) * 0.5 - 2.0,
        );
        let mid_b = (
            (b.0 + tip.0) * 0.5 - outward * 1.5,
            (b.1 + tip.1) * 0.5 - 3.5,
        );
        if a_is_outer {
            Self {
                outer_base: a,
                outer_mid: mid_a,
                tip,
                inner_mid: mid_b,
                inner_base: b,
            }
        } else {
            Self {
                outer_base: b,
                outer_mid: mid_b,
                tip,
                inner_mid: mid_a,
                inner_base: a,
            }
        }
    }

    pub(in super::super) fn mirror(self) -> Self {
        let mx = |p: (f32, f32)| (HEAD_MIRROR_X - p.0, p.1);
        Self {
            outer_base: mx(self.outer_base),
            outer_mid: mx(self.outer_mid),
            tip: mx(self.tip),
            inner_mid: mx(self.inner_mid),
            inner_base: mx(self.inner_base),
        }
    }

    pub(in super::super) fn lerp(self, other: Self, t: f32) -> Self {
        Self {
            outer_base: lerp_pair(self.outer_base, other.outer_base, t),
            outer_mid: lerp_pair(self.outer_mid, other.outer_mid, t),
            tip: lerp_pair(self.tip, other.tip, t),
            inner_mid: lerp_pair(self.inner_mid, other.inner_mid, t),
            inner_base: lerp_pair(self.inner_base, other.inner_base, t),
        }
    }

    pub(in super::super) fn pivot(self) -> (f32, f32) {
        midpoint(self.outer_base, self.inner_base)
    }

    pub(in super::super) fn to_path(self) -> Option<Path> {
        let mut pb = PathBuilder::new();
        pb.move_to(self.outer_base.0, self.outer_base.1);
        pb.quad_to(self.outer_mid.0, self.outer_mid.1, self.tip.0, self.tip.1);
        pb.quad_to(
            self.inner_mid.0,
            self.inner_mid.1,
            self.inner_base.0,
            self.inner_base.1,
        );
        pb.close();
        pb.finish()
    }
}

#[inline]
fn lerp_pair(a: (f32, f32), b: (f32, f32), t: f32) -> (f32, f32) {
    (lerp(a.0, b.0, t), lerp(a.1, b.1, t))
}
