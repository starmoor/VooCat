//! 连续 2.5D 错峰转身渲染：在头/躯干/尾偏航过渡期间以正面饱满轮廓衔接左右镜像稳态，避免过零瞬切。

use std::f32::consts::PI;

use tiny_skia::{Color, Path, PathBuilder, Transform};
use whisker_core::pose::{Collar, HEAD_CENTER, Prop};
use whisker_core::rig::{LegRig, RigPose};

use super::body::{
    TorsoCubics, draw_articulated_paw, draw_tail_rig, leg_capsule_path, torso_envelope_cubics,
};
use super::fx::{
    draw_collar_rig, draw_ground_fx, draw_nest, draw_panic_run_fx, draw_spiky_back_fur,
};
use super::head::{draw_face_rig, draw_zzz, head_contour_path};
use super::{CANVAS, LINE, Look};
use crate::canvas::{self, Canvas};

const CANVAS_F: f32 = CANVAS as f32;
const CX: f32 = CANVAS_F * 0.5;
const HEAD_MIRROR_X: f32 = HEAD_CENTER.0 * 2.0;

#[derive(Clone, Copy)]
struct TurnState {
    body_yaw: f32,
    head_yaw: f32,
    tail_yaw: f32,
    u_body: f32,
    u_head: f32,
    front_body: f32,
    front_head: f32,
    front_tail: f32,
    sin_body: f32,
    lift_y: f32,
    stand_w: f32,
}

impl TurnState {
    fn from_rig(rig: &RigPose) -> Self {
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
struct ProjectedLeg {
    rig: LegRig,
    depth: f32,
}

#[derive(Clone, Copy)]
struct EarQuad {
    outer_base: (f32, f32),
    outer_mid: (f32, f32),
    tip: (f32, f32),
    inner_mid: (f32, f32),
    inner_base: (f32, f32),
}

impl EarQuad {
    fn from_ear(
        a: (f32, f32),
        b: (f32, f32),
        tip: (f32, f32),
        outward: f32,
        a_is_outer: bool,
    ) -> Self {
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

    fn mirror(self) -> Self {
        let mx = |p: (f32, f32)| (HEAD_MIRROR_X - p.0, p.1);
        Self {
            outer_base: mx(self.outer_base),
            outer_mid: mx(self.outer_mid),
            tip: mx(self.tip),
            inner_mid: mx(self.inner_mid),
            inner_base: mx(self.inner_base),
        }
    }

    fn lerp(self, other: Self, t: f32) -> Self {
        Self {
            outer_base: lerp_pair(self.outer_base, other.outer_base, t),
            outer_mid: lerp_pair(self.outer_mid, other.outer_mid, t),
            tip: lerp_pair(self.tip, other.tip, t),
            inner_mid: lerp_pair(self.inner_mid, other.inner_mid, t),
            inner_base: lerp_pair(self.inner_base, other.inner_base, t),
        }
    }

    fn pivot(self) -> (f32, f32) {
        midpoint(self.outer_base, self.inner_base)
    }

    fn to_path(self) -> Option<Path> {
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

/// 在 `rig.is_turning()` 期间绘制头 -> 躯干 -> 尾错峰过渡的 2.5D 转身猫。
pub(super) fn draw_turning_cat(
    cv: &mut Canvas,
    rig: &RigPose,
    look: &Look,
    origin: (f32, f32),
) -> Option<()> {
    let ts = TurnState::from_rig(rig);
    let origin_t = Transform::from_translate(origin.0, origin.1);

    if rig.ground_alpha > 0.01 || rig.landing_dust > 0.01 {
        draw_ground_fx(cv, rig, origin);
    }
    if rig.prop == Prop::Nest {
        // 猫窝在右朝稳态时中心位于 x = 103（偏离画布中线 7px），按 body_yaw 连续平移对齐两端。
        let nest_t = Transform::from_translate(7.0 * (ts.body_yaw - 1.0), 0.0)
            .post_translate(origin.0, origin.1);
        draw_nest(cv, look, nest_t)?;
    }
    if rig.panic_run > 0.08 && ts.body_yaw.abs() > 0.25 {
        let fx_t = Transform::from_translate(-CX, 0.0)
            .post_scale(ts.body_yaw, 1.0)
            .post_translate(CX + origin.0, origin.1);
        draw_panic_run_fx(cv, rig, look, fx_t);
    }

    // 1. 尾巴始终在面向镜头的转身躯干后方，并按 tail_yaw 滞后甩过。
    draw_turning_tail(cv, rig, &ts, look, origin_t)?;

    // 2. 四肢圆柱投影与深度排序（远侧在躯干后，近侧与躯干融合描边）。
    let hide_far = rig.dangle <= 0.15 && (rig.sit_blend > 0.6 || rig.lie_blend > 0.6);
    let legs = project_legs(rig, &ts, hide_far);
    let mut leg_paths = Vec::with_capacity(4);
    for leg in &legs {
        leg_paths.push(leg_capsule_path(&leg.rig)?);
    }

    let mut far_order: Vec<usize> = (0..4).filter(|&i| legs[i].depth < 0.0).collect();
    far_order.sort_by(|&a, &b| legs[a].depth.total_cmp(&legs[b].depth));
    for i in far_order {
        let blend = ((legs[i].depth + 6.0) / 6.0).clamp(0.0, 1.0);
        let fill = lerp_color(look.far, look.fur, blend);
        cv.outlined(&leg_paths[i], fill, look.outline, LINE, origin_t);
        let paw = legs[i].rig.paw;
        if let Some(mitten) = canvas::oval(paw[0] - 5.5, paw[1] - 7.5, paw[0] + 5.5, paw[1] + 0.5) {
            cv.fill(&mitten, look.cream, origin_t);
        }
    }

    // 3. 躯干包络（左右稳态轮廓顺时针对齐插值，正面时自然收拢为圆润梨形）。
    let torso = projected_torso_path(rig, &ts)?;
    let mut near_order: Vec<usize> = (0..4).filter(|&i| legs[i].depth >= 0.0).collect();
    near_order.sort_by(|&a, &b| legs[a].depth.total_cmp(&legs[b].depth));
    let mut union_refs: Vec<&Path> = Vec::with_capacity(1 + near_order.len());
    union_refs.push(&torso);
    for &i in &near_order {
        union_refs.push(&leg_paths[i]);
    }
    cv.outlined_union(&union_refs, look.fur, look.outline, LINE, origin_t);

    // 4. 肚皮浅色绒毛与背部虎斑（虎斑在转向正面时柔和隐入背后）。
    draw_turning_torso_markings(cv, rig, &ts, &torso, look, origin_t);

    // 5. 近侧爪尖白袜与趾缝（坐/趴在接近稳态时跳过重叠副本，避免描边叠加）。
    for &i in &near_order {
        if hide_far && ts.front_body <= 0.02 && (i == 1 || i == 3) {
            continue;
        }
        if rig.lie_blend > 0.6 && ts.front_body > 0.45 && (i == 2 || i == 3) {
            continue;
        }
        draw_articulated_paw(cv, &legs[i].rig, look, origin_t);
    }

    if rig.fur_puff > 0.6 && ts.body_yaw.abs() > 0.2 {
        let back_t = Transform::from_translate(-CX, 0.0)
            .post_scale(ts.body_yaw, 1.0)
            .post_translate(CX + origin.0, origin.1 + ts.lift_y);
        draw_spiky_back_fur(cv, rig, look, back_t);
    }

    // 6. 项圈随颈部与头部偏航平滑居中。
    if rig.collar != Collar::None {
        draw_turning_collar(cv, rig, &ts, look, origin_t);
    }

    // 7. 头部按 head_yaw 先行转向，五官与屏幕空间视线跨零连续过渡。
    draw_turning_head(cv, rig, &ts, look, origin)?;
    Some(())
}

fn draw_turning_tail(
    cv: &mut Canvas,
    rig: &RigPose,
    ts: &TurnState,
    look: &Look,
    origin_t: Transform,
) -> Option<()> {
    let weights = [0.0f32, 0.45, 0.80, 1.0];
    let mut scratch = *rig;
    for (i, w) in weights.into_iter().enumerate() {
        let yaw_i = lerp(ts.body_yaw, ts.tail_yaw, w);
        let pt = rig.tail[i];
        let y_lift = if i == 0 {
            ts.lift_y
        } else {
            ts.lift_y * (1.0 - w) - 6.0 * ts.front_tail * w
        };
        scratch.tail[i] = [proj_x(pt[0], yaw_i), pt[1] + y_lift];
    }
    draw_tail_rig(cv, &scratch, look, origin_t)
}

fn project_legs(rig: &RigPose, ts: &TurnState, hide_far: bool) -> [ProjectedLeg; 4] {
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

fn projected_torso_path(rig: &RigPose, ts: &TurnState) -> Option<Path> {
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

fn draw_turning_torso_markings(
    cv: &mut Canvas,
    rig: &RigPose,
    ts: &TurnState,
    torso: &Path,
    look: &Look,
    origin_t: Transform,
) {
    let cx_r = (rig.pelvis[0] + rig.chest[0]) * 0.5 + 12.0 * rig.sit_blend + 3.0;
    let bx = proj_x(cx_r, ts.body_yaw);
    let bib_scale = 0.72 * ts.stand_w + 0.80 * rig.sit_blend + 0.72 * rig.lie_blend;
    let bhw = 29.0 * lerp(1.0, bib_scale, ts.front_body);
    let cy = (rig.pelvis[1] + rig.torso_belly_drop) * 0.5;
    let belly = canvas::oval(
        bx - bhw,
        cy - 16.0 - 8.0 * rig.sit_blend - 6.0 * ts.front_body + ts.lift_y,
        bx + bhw,
        rig.torso_belly_drop + 4.0 + ts.lift_y,
    );

    let stripe_alpha = (ts.body_yaw.abs() * 255.0).round().clamp(0.0, 255.0) as u8;
    let stripe_color = Color::from_rgba8(
        (look.stripe.red() * 255.0).round().clamp(0.0, 255.0) as u8,
        (look.stripe.green() * 255.0).round().clamp(0.0, 255.0) as u8,
        (look.stripe.blue() * 255.0).round().clamp(0.0, 255.0) as u8,
        stripe_alpha,
    );

    cv.clipped(torso, origin_t, |layer| {
        if let Some(belly) = &belly {
            layer.fill(belly, look.cream, Transform::identity());
        }
        if stripe_alpha > 4 {
            let start_x = rig.pelvis[0] - 2.0;
            let y0 = rig.torso_back_arch - 3.0 + ts.lift_y;
            for i in 0..3 {
                let sx = proj_x(start_x + i as f32 * 16.0, ts.body_yaw);
                let mut sb = PathBuilder::new();
                sb.move_to(sx, y0);
                sb.quad_to(
                    sx + 3.5 * ts.body_yaw,
                    y0 + 13.0,
                    sx - 2.0 * ts.body_yaw,
                    y0 + 25.0,
                );
                if let Some(stripe) = sb.finish() {
                    layer.stroke(&stripe, stripe_color, 6.0, Transform::identity());
                }
            }
        }
    });
}

fn draw_turning_collar(
    cv: &mut Canvas,
    rig: &RigPose,
    ts: &TurnState,
    look: &Look,
    origin_t: Transform,
) {
    let neck_x = proj_x(rig.neck[0], ts.body_yaw);
    let head_x = proj_x(rig.head[0], ts.head_yaw);
    // `draw_collar_rig` 吊坠相对 nx 偏移 +1px，补偿 (body_yaw - 1.0) 使左右稳态对齐。
    let charm_bias = ts.body_yaw - 1.0;
    let mut scratch = *rig;
    scratch.neck = [neck_x + charm_bias, rig.neck[1] + ts.lift_y];
    scratch.head = [head_x + charm_bias, rig.head[1] + ts.lift_y];
    draw_collar_rig(cv, &scratch, look, origin_t);
}

fn draw_turning_head(
    cv: &mut Canvas,
    rig: &RigPose,
    ts: &TurnState,
    look: &Look,
    origin: (f32, f32),
) -> Option<()> {
    let hx = proj_x(rig.head[0], ts.head_yaw);
    let hy = rig.head[1] + ts.lift_y;
    let tilt = rig.head_tilt * ts.head_yaw;
    let head_sx = 1.0 - 0.05 * ts.front_head;
    let head_local = Transform::from_translate(-HEAD_CENTER.0, -HEAD_CENTER.1)
        .post_scale(head_sx, 1.0)
        .post_translate(HEAD_CENTER.0, HEAD_CENTER.1)
        .post_concat(canvas::rotate_about(HEAD_CENTER, tilt))
        .post_translate(hx - HEAD_CENTER.0, hy - HEAD_CENTER.1);
    let head_t = head_local.post_translate(origin.0, origin.1);
    let ear_rot = |pivot: (f32, f32), ear_tilt: f32| {
        canvas::rotate_about(pivot, ear_tilt)
            .post_concat(head_local)
            .post_translate(origin.0, origin.1)
    };

    // 左右耳按外缘/内缘对齐插值，避免跨零时耳廓翻转。
    let outer_rl = EarQuad::from_ear((94.0, 56.0), (121.0, 36.0), (94.0, 14.0), -1.0, true);
    let outer_rr = EarQuad::from_ear((133.0, 34.0), (162.0, 50.0), (156.0, 11.0), 1.0, false);
    let inner_rl = EarQuad::from_ear((101.0, 51.0), (117.0, 39.0), (100.0, 23.0), -0.6, true);
    let inner_rr = EarQuad::from_ear((138.0, 38.0), (154.0, 48.0), (151.0, 20.0), 0.6, false);

    let ear_pairs = [
        (
            outer_rr.mirror().lerp(outer_rl, ts.u_head),
            inner_rr.mirror().lerp(inner_rl, ts.u_head),
            lerp(-rig.ear_r, rig.ear_l, ts.u_head),
        ),
        (
            outer_rl.mirror().lerp(outer_rr, ts.u_head),
            inner_rl.mirror().lerp(inner_rr, ts.u_head),
            lerp(-rig.ear_l, rig.ear_r, ts.u_head),
        ),
    ];
    for (outer, _, ear_tilt) in ear_pairs {
        let path = outer.to_path()?;
        cv.outlined(
            &path,
            look.fur,
            look.outline,
            LINE,
            ear_rot(outer.pivot(), ear_tilt),
        );
    }
    for (outer, inner, ear_tilt) in ear_pairs {
        let t = ear_rot(outer.pivot(), ear_tilt);
        let path = inner.to_path()?;
        cv.fill(&path, look.pink, t);
        let tuft_c = inner.pivot();
        if let Some(tuft) = canvas::oval(
            tuft_c.0 - 4.5,
            tuft_c.1 - 2.5,
            tuft_c.0 + 4.5,
            tuft_c.1 + 3.5,
        ) {
            cv.fill(&tuft, look.cream, t);
        }
    }

    let head_contour = head_contour_path(rig.fur_puff)?;
    cv.outlined(&head_contour, look.fur, look.outline, LINE, head_t);

    let mut hb = PathBuilder::new();
    for (x, len) in [(117.0, 12.0), (129.0, 14.5), (141.0, 12.0)] {
        hb.move_to(x - 0.8 * ts.head_yaw, 33.5);
        hb.quad_to(
            x + 0.6 * ts.head_yaw,
            33.5 + len * 0.55,
            x - 0.4 * ts.head_yaw,
            33.5 + len,
        );
    }
    for (x0, y0, x1, y1) in [
        (89.0, 62.0, 99.0, 64.0),
        (88.5, 70.0, 98.5, 71.0),
        (169.0, 62.0, 159.0, 64.0),
        (169.5, 70.0, 159.5, 71.0),
    ] {
        hb.move_to(x0, y0);
        hb.line_to(x1, y1);
    }
    let marks = hb.finish();
    let face_dx = 5.0 * (ts.head_yaw - 1.0);
    let muzzle = canvas::oval(113.0 + face_dx, 74.0, 155.0 + face_dx, 100.0);
    cv.clipped(&head_contour, head_t, |layer| {
        if let Some(m) = &muzzle {
            layer.fill(m, look.cream, Transform::identity());
        }
        if let Some(marks) = &marks {
            layer.stroke(marks, look.stripe, 3.8, Transform::identity());
        }
    });

    let mut face_rig = *rig;
    face_rig.gaze_x = rig.gaze_screen_x;
    face_rig.eye_l = lerp(rig.eye_r, rig.eye_l, ts.u_head);
    face_rig.eye_r = lerp(rig.eye_l, rig.eye_r, ts.u_head);
    let face_t = Transform::from_translate(face_dx, 0.0).post_concat(head_t);
    draw_face_rig(cv, &face_rig, look, face_t)?;

    if rig.lie_blend > 0.7 && rig.eye_open < 0.2 {
        let sign = if ts.head_yaw < 0.0 { -1.0 } else { 1.0 };
        let zzz_t = Transform::from_translate(-HEAD_CENTER.0, 0.0)
            .post_scale(sign, 1.0)
            .post_translate(HEAD_CENTER.0, 0.0)
            .post_concat(head_t);
        draw_zzz(cv, zzz_t)?;
    }
    Some(())
}

#[inline]
fn proj_x(x: f32, yaw: f32) -> f32 {
    CX + (x - CX) * yaw
}

#[inline]
fn lerp(a: f32, b: f32, t: f32) -> f32 {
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

#[inline]
fn midpoint(a: (f32, f32), b: (f32, f32)) -> (f32, f32) {
    ((a.0 + b.0) * 0.5, (a.1 + b.1) * 0.5)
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

fn lerp_color(a: Color, b: Color, t: f32) -> Color {
    let ch = |x: f32, y: f32| (lerp(x, y, t) * 255.0).round().clamp(0.0, 255.0) as u8;
    Color::from_rgba8(
        ch(a.red(), b.red()),
        ch(a.green(), b.green()),
        ch(a.blue(), b.blue()),
        ch(a.alpha(), b.alpha()),
    )
}
