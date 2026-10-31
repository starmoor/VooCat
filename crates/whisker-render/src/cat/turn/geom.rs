//! 2.5D 错峰转身渲染的状态计算、躯干与四肢投影、耳廓对齐及几何插值辅助。

use std::f32::consts::PI;

use tiny_skia::{Color, Path, PathBuilder};
use whisker_core::pose::HEAD_CENTER;
use whisker_core::rig::{LegRig, RigPose};

use super::super::CANVAS;
use super::super::body::{TorsoCubics, torso_envelope_cubics};
use super::super::head::{EarSpec, midpoint};

const CANVAS_F: f32 = CANVAS as f32;
pub(super) const CX: f32 = CANVAS_F * 0.5;
const HEAD_MIRROR_X: f32 = HEAD_CENTER.0 * 2.0;

#[derive(Clone, Copy)]
pub(super) struct TurnState {
    pub(super) body_yaw: f32,
    pub(super) head_yaw: f32,
    pub(super) tail_yaw: f32,
    pub(super) u_body: f32,
    pub(super) u_head: f32,
    pub(super) front_body: f32,
    pub(super) front_head: f32,
    pub(super) front_tail: f32,
    pub(super) sin_body: f32,
    pub(super) lift_y: f32,
    pub(super) stand_w: f32,
}

impl TurnState {
    pub(super) fn from_rig(rig: &RigPose) -> Self {
        let body_yaw = rig.facing_scale.clamp(-1.0, 1.0);
        let head_yaw = rig.head_yaw.clamp(-1.0, 1.0);
        let tail_yaw = rig.tail_yaw.clamp(-1.0, 1.0);
        let front_body = (1.0 - body_yaw * body_yaw).max(0.0);
        let front_head = (1.0 - head_yaw * head_yaw).max(0.0);
        let front_tail = (1.0 - tail_yaw * tail_yaw).max(0.0);
        let stand_w = (1.0 - rig.sit_blend - rig.lie_blend).clamp(0.0, 1.0);
        Self {
            body_yaw,
            head_yaw,
            tail_yaw,
            u_body: (body_yaw + 1.0) * 0.5,
            u_head: (head_yaw + 1.0) * 0.5,
            front_body,
            front_head,
            front_tail,
            sin_body: front_body.sqrt(),
            lift_y: -2.0 * front_body * (1.0 - rig.lie_blend * 0.7),
            stand_w,
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct ProjectedLeg {
    pub(super) rig: LegRig,
    pub(super) depth: f32,
}

#[derive(Clone, Copy)]
pub(super) struct EarQuad {
    outer_base: (f32, f32),
    outer_mid: (f32, f32),
    tip: (f32, f32),
    inner_mid: (f32, f32),
    inner_base: (f32, f32),
}

impl EarQuad {
    pub(super) fn from_spec((a, b, tip, outward): EarSpec, a_is_outer: bool) -> Self {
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

    pub(super) fn mirror(self) -> Self {
        let mx = |p: (f32, f32)| (HEAD_MIRROR_X - p.0, p.1);
        Self {
            outer_base: mx(self.outer_base),
            outer_mid: mx(self.outer_mid),
            tip: mx(self.tip),
            inner_mid: mx(self.inner_mid),
            inner_base: mx(self.inner_base),
        }
    }

    pub(super) fn lerp(self, other: Self, t: f32) -> Self {
        Self {
            outer_base: lerp_pair(self.outer_base, other.outer_base, t),
            outer_mid: lerp_pair(self.outer_mid, other.outer_mid, t),
            tip: lerp_pair(self.tip, other.tip, t),
            inner_mid: lerp_pair(self.inner_mid, other.inner_mid, t),
            inner_base: lerp_pair(self.inner_base, other.inner_base, t),
        }
    }

    pub(super) fn pivot(self) -> (f32, f32) {
        midpoint(self.outer_base, self.inner_base)
    }

    pub(super) fn to_path(self) -> Option<Path> {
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

pub(super) fn project_legs(rig: &RigPose, ts: &TurnState, hide_far: bool) -> [ProjectedLeg; 4] {
    let step_amp =
        (1.0 - rig.dangle).max(0.0) * (1.0 - rig.lie_blend).max(0.0) * (1.0 - 0.65 * rig.sit_blend);
    let phase = (ts.body_yaw * PI).sin();
    let step_fa = phase.max(0.0) * 5.0 * step_amp;
    let step_fb = (-phase).max(0.0) * 5.0 * step_amp;
    let step_ba = if hide_far {
        0.0
    } else {
        (-phase).max(0.0) * 4.0 * step_amp
    };
    let step_bb = if hide_far {
        0.0
    } else {
        phase.max(0.0) * 4.0 * step_amp
    };

    let (fl0, fl1, fr0, fr1, bl0, bl1, br0, br1, front_spread, back_spread) = if hide_far {
        let m0 = mirror_leg(rig.legs[0]);
        let m2 = mirror_leg(rig.legs[2]);
        let loaf = 1.0 - 0.35 * rig.lie_blend;
        (
            m0,
            rig.legs[0],
            m0,
            rig.legs[0],
            m2,
            rig.legs[2],
            m2,
            rig.legs[2],
            8.5 * loaf,
            19.0 * loaf,
        )
    } else {
        (
            mirror_leg(rig.legs[1]),
            rig.legs[0],
            mirror_leg(rig.legs[0]),
            rig.legs[1],
            mirror_leg(rig.legs[3]),
            rig.legs[2],
            mirror_leg(rig.legs[2]),
            rig.legs[3],
            14.0,
            16.0,
        )
    };

    let build = |left: LegRig, right: LegRig, lateral: f32, step: f32, depth: f32| {
        let mut leg = lerp_leg(left, right, ts.u_body);
        let dx = lateral * ts.sin_body;
        let paw_lift = if rig.dangle > 0.15 { ts.lift_y } else { -step };
        leg.hip = [leg.hip[0] + dx, leg.hip[1] + ts.lift_y];
        leg.knee = [leg.knee[0] + dx, leg.knee[1] + ts.lift_y - step * 0.45];
        leg.paw = [leg.paw[0] + dx, leg.paw[1] + paw_lift];
        ProjectedLeg { rig: leg, depth }
    };

    let (z_fa, z_fb, z_ba, z_bb) = if hide_far {
        (1.0, 1.0, 0.5, 0.5)
    } else {
        (
            11.0 * ts.body_yaw + 14.0 * ts.sin_body,
            -11.0 * ts.body_yaw + 14.0 * ts.sin_body,
            11.0 * ts.body_yaw - 14.0 * ts.sin_body,
            -11.0 * ts.body_yaw - 14.0 * ts.sin_body,
        )
    };

    [
        build(fl0, fl1, -front_spread, step_fa, z_fa),
        build(fr0, fr1, front_spread, step_fb, z_fb),
        build(bl0, bl1, -back_spread, step_ba, z_ba),
        build(br0, br1, back_spread, step_bb, z_bb),
    ]
}

fn mirror_torso_cw(r: &TorsoCubics) -> TorsoCubics {
    let m = |pt: [f32; 2]| [CANVAS_F - pt[0], pt[1]];
    let (c1a, c1b, p1) = r.segs[0];
    let (c2a, c2b, p2) = r.segs[1];
    let (c3a, c3b, p3) = r.segs[2];
    let (c4a, c4b, _p0) = r.segs[3];
    TorsoCubics {
        start: m(p2),
        segs: [
            (m(c2b), m(c2a), m(p1)),
            (m(c1b), m(c1a), m(r.start)),
            (m(c4b), m(c4a), m(p3)),
            (m(c3b), m(c3a), m(p2)),
        ],
    }
}

pub(super) fn projected_torso_path(rig: &RigPose, ts: &TurnState) -> Option<Path> {
    let right = torso_envelope_cubics(rig);
    let left = mirror_torso_cw(&right);
    let back_y = rig.torso_back_arch;
    let span_y = (rig.torso_belly_drop - back_y).max(1.0);
    let base_squeeze = 0.64 * ts.stand_w + 0.80 * rig.sit_blend + 0.64 * rig.lie_blend;

    let blend_pt = |a: [f32; 2], b: [f32; 2]| -> (f32, f32) {
        let mx = lerp(a[0], b[0], ts.u_body);
        let my = lerp(a[1], b[1], ts.u_body);
        let y_t = ((my - back_y) / span_y).clamp(0.0, 1.0);
        let squeeze = base_squeeze * (0.84 + 0.24 * y_t);
        let sx = lerp(1.0, squeeze, ts.front_body);
        (CX + (mx - CX) * sx, my + ts.lift_y)
    };

    let start = blend_pt(left.start, right.start);
    let mut pb = PathBuilder::new();
    pb.move_to(start.0, start.1);
    for (ls, rs) in left.segs.into_iter().zip(right.segs) {
        let c1 = blend_pt(ls.0, rs.0);
        let c2 = blend_pt(ls.1, rs.1);
        let end = blend_pt(ls.2, rs.2);
        pb.cubic_to(c1.0, c1.1, c2.0, c2.1, end.0, end.1);
    }
    pb.close();
    pb.finish()
}

#[inline]
pub(super) fn proj_x(x: f32, yaw: f32) -> f32 {
    CX + (x - CX) * yaw
}

#[inline]
pub(super) fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

#[inline]
fn lerp2(a: [f32; 2], b: [f32; 2], t: f32) -> [f32; 2] {
    [lerp(a[0], b[0], t), lerp(a[1], b[1], t)]
}

#[inline]
fn lerp_pair(a: (f32, f32), b: (f32, f32), t: f32) -> (f32, f32) {
    (lerp(a.0, b.0, t), lerp(a.1, b.1, t))
}

fn mirror_leg(mut leg: LegRig) -> LegRig {
    leg.hip[0] = CANVAS_F - leg.hip[0];
    leg.knee[0] = CANVAS_F - leg.knee[0];
    leg.paw[0] = CANVAS_F - leg.paw[0];
    leg
}

fn lerp_leg(a: LegRig, b: LegRig, t: f32) -> LegRig {
    LegRig {
        hip: lerp2(a.hip, b.hip, t),
        knee: lerp2(a.knee, b.knee, t),
        paw: lerp2(a.paw, b.paw, t),
        width: lerp(a.width, b.width, t),
        paw_spread: lerp(a.paw_spread, b.paw_spread, t),
        pad_vis: lerp(a.pad_vis, b.pad_vis, t),
    }
}

pub(super) fn lerp_color(a: Color, b: Color, t: f32) -> Color {
    let ch = |x: f32, y: f32| (lerp(x, y, t) * 255.0).round().clamp(0.0, 255.0) as u8;
    Color::from_rgba8(
        ch(a.red(), b.red()),
        ch(a.green(), b.green()),
        ch(a.blue(), b.blue()),
        ch(a.alpha(), b.alpha()),
    )
}
