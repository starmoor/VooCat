//! 连续 2.5D 错峰转身渲染：在头/躯干/尾偏航过渡期间以正面饱满轮廓衔接左右镜像稳态，避免过零瞬切。
//! 子模块导航：转身投影与几何插值辅助 `geom`。

use tiny_skia::{Path, PathBuilder, Transform};
use whisker_core::pose::{Collar, HEAD_CENTER};
use whisker_core::rig::RigPose;
use whisker_core::stage_prop::{PropKind, PropLayer};

use crate::stage_prop;

use super::body::{draw_articulated_paw, draw_tail_rig, leg_capsule_path};
use super::coat::{self, CoatPattern};
use super::fx::{draw_collar_rig, draw_ground_fx};
use super::head::{
    INNER_EARS, OUTER_EARS, draw_ear_tuft, draw_face_rig, draw_zzz, head_contour_path_with_chub,
    scale_about,
};
use super::panic::{
    draw_panic_run_fx, draw_spiky_back_fur, draw_spiky_belly_fur, draw_spiky_head_fur,
};
use super::{LINE, Look, with_alpha};
use crate::canvas::{self, Canvas};

mod geom;

use geom::{CX, EarQuad, TurnState, lerp, lerp_color, proj_x, project_legs, projected_torso_path};

/// 在 `rig.is_turning()` 期间绘制头 -> 躯干 -> 尾错峰过渡的 2.5D 转身猫。
pub(super) fn draw_turning_cat(
    cv: &mut Canvas,
    rig: &RigPose,
    look: &Look,
    origin: (f32, f32),
) -> Option<()> {
    let ts = TurnState::from_rig(rig);
    // 与 `draw_rig_at` 一致：体型缩放以脚底 y=150 为锚点，仅作用于猫体，舞台道具保持未缩放落地。
    let cat_t =
        scale_about((CX, 150.0), rig.physique.body_scale).post_translate(origin.0, origin.1);
    let active_prop = rig.effective_stage_prop();
    let prop_t = {
        let abs_s = ts.body_yaw.abs();
        let sign = if ts.body_yaw >= 0.0 { 1.0 } else { -1.0 };
        Transform::from_translate(-CX, -150.0)
            .post_scale(sign * (0.64 + 0.36 * abs_s), 1.0 + 0.06 * (1.0 - abs_s))
            .post_translate(CX + origin.0, 150.0 + origin.1)
    };

    if rig.ground_alpha > 0.01 || rig.landing_dust > 0.01 {
        draw_ground_fx(cv, rig, origin);
    }
    if let Some(sp) = active_prop {
        if sp.kind == PropKind::Nest {
            // 猫窝在右朝稳态时中心位于 x = 103（偏离画布中线 7px），按 body_yaw 连续平移对齐两端。
            let nest_t = Transform::from_translate(7.0 * (ts.body_yaw - 1.0), 0.0)
                .post_translate(origin.0, origin.1);
            stage_prop::draw_nest_at(cv, look, sp.phase, nest_t)?;
        } else {
            stage_prop::draw_layer(cv, rig, look, prop_t, PropLayer::BehindCat)?;
        }
    }
    if rig.panic_run > 0.08 && ts.body_yaw.abs() > 0.25 {
        let fx_t = Transform::from_translate(-CX, 0.0)
            .post_scale(ts.body_yaw, 1.0)
            .post_translate(CX, 0.0)
            .post_concat(cat_t);
        draw_panic_run_fx(cv, rig, look, fx_t);
    }

    // 1. 尾巴始终在面向镜头的转身躯干后方，并按 tail_yaw 滞后甩过。
    draw_turning_tail(cv, rig, &ts, look, cat_t)?;

    // 2. 四肢圆柱投影与深度排序（远侧在躯干后，近侧与躯干融合描边）。
    let hide_far = rig.dangle <= 0.15 && (rig.sit_blend > 0.6 || rig.lie_blend > 0.6);
    let legs = project_legs(rig, &ts, hide_far);
    let leg_paths = [
        leg_capsule_path(&legs[0].rig)?,
        leg_capsule_path(&legs[1].rig)?,
        leg_capsule_path(&legs[2].rig)?,
        leg_capsule_path(&legs[3].rig)?,
    ];

    let mut order = [0usize, 1, 2, 3];
    order.sort_by(|&a, &b| legs[a].depth.total_cmp(&legs[b].depth));
    let split = order.partition_point(|&i| legs[i].depth < 0.0);
    let (far_order, near_order) = order.split_at(split);
    for &i in far_order {
        let blend = ((legs[i].depth + 6.0) / 6.0).clamp(0.0, 1.0);
        let fill = lerp_color(look.far, look.fur, blend);
        cv.outlined(&leg_paths[i], fill, look.outline, LINE, cat_t);
        let paw = legs[i].rig.paw;
        if let Some(mitten) = canvas::oval(paw[0] - 5.5, paw[1] - 7.5, paw[0] + 5.5, paw[1] + 0.5) {
            cv.fill(&mitten, look.cream, cat_t);
        }
    }

    // 3. 躯干包络（左右稳态轮廓顺时针对齐插值，正面时自然收拢为圆润梨形）。
    let torso = projected_torso_path(rig, &ts)?;
    let mut union_refs = [&torso; 5];
    for (slot, &i) in near_order.iter().enumerate() {
        union_refs[slot + 1] = &leg_paths[i];
    }
    cv.outlined_union(
        &union_refs[..=near_order.len()],
        look.fur,
        look.outline,
        LINE,
        cat_t,
    );

    // 4. 肚皮浅色绒毛与品种背部斑纹（转向正面时柔和隐入背后）。
    draw_turning_torso_markings(cv, rig, &ts, &torso, look, cat_t);

    // 5. 近侧爪尖白袜与趾缝（坐/趴在接近稳态时跳过重叠副本，避免描边叠加）。
    for &i in near_order {
        if hide_far && ts.front_body <= 0.02 && (i == 1 || i == 3) {
            continue;
        }
        if rig.lie_blend > 0.6 && ts.front_body > 0.45 && (i == 2 || i == 3) {
            continue;
        }
        draw_articulated_paw(cv, &legs[i].rig, look, cat_t);
    }

    if rig.fur_puff > 0.45 && ts.body_yaw.abs() > 0.2 {
        let back_t = Transform::from_translate(-CX, 0.0)
            .post_scale(ts.body_yaw, 1.0)
            .post_translate(CX, ts.lift_y)
            .post_concat(cat_t);
        draw_spiky_back_fur(cv, rig, look, back_t);
        if rig.fur_puff > 0.62 {
            draw_spiky_belly_fur(cv, rig, look, back_t);
        }
    }

    // 6. 项圈随颈部与头部偏航平滑居中。
    if rig.collar != Collar::None {
        draw_turning_collar(cv, rig, &ts, look, cat_t);
    }

    // 7. 头部按 head_yaw 先行转向，五官与屏幕空间视线跨零连续过渡。
    draw_turning_head(cv, rig, &ts, look, cat_t)?;

    if active_prop.is_some_and(|sp| sp.kind != PropKind::Nest) {
        stage_prop::draw_layer(cv, rig, look, prop_t, PropLayer::InFrontOfCat)?;
    }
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
    let stripe_color = with_alpha(look.stripe, stripe_alpha);

    cv.clipped(torso, origin_t, |layer| {
        if let Some(belly) = &belly {
            layer.fill(belly, look.cream, Transform::identity());
        }
        if stripe_alpha > 4 {
            if look.pattern == CoatPattern::Tabby {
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
            } else {
                let mark_t = Transform::from_translate(-CX, 0.0)
                    .post_scale(ts.body_yaw, 1.0)
                    .post_translate(CX, ts.lift_y);
                coat::draw_torso_pattern(layer, rig, look, mark_t, ts.body_yaw.abs());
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
    cat_t: Transform,
) -> Option<()> {
    let hx = proj_x(rig.head[0], ts.head_yaw);
    let hy = rig.head[1] + ts.lift_y;
    let tilt = rig.head_tilt * ts.head_yaw;
    let head_sx = 1.0 - 0.05 * ts.front_head;
    let head_local = scale_about(HEAD_CENTER, rig.physique.head_scale)
        .post_concat(Transform::from_translate(-HEAD_CENTER.0, -HEAD_CENTER.1))
        .post_scale(head_sx, 1.0)
        .post_translate(HEAD_CENTER.0, HEAD_CENTER.1)
        .post_concat(canvas::rotate_about(HEAD_CENTER, tilt))
        .post_translate(hx - HEAD_CENTER.0, hy - HEAD_CENTER.1);
    let head_t = head_local.post_concat(cat_t);
    let ear_rot = |pivot: (f32, f32), ear_tilt: f32| {
        scale_about(pivot, rig.physique.ear_scale)
            .post_concat(canvas::rotate_about(pivot, ear_tilt))
            .post_concat(head_local)
            .post_concat(cat_t)
    };

    // 左右耳按外缘/内缘对齐插值，避免跨零时耳廓翻转。
    let outer_rl = EarQuad::from_spec(OUTER_EARS[0], true);
    let outer_rr = EarQuad::from_spec(OUTER_EARS[1], false);
    let inner_rl = EarQuad::from_spec(INNER_EARS[0], true);
    let inner_rr = EarQuad::from_spec(INNER_EARS[1], false);
    let ear_col_l = coat::ear_fill_color(look, 0);
    let ear_col_r = coat::ear_fill_color(look, 1);

    let ear_pairs = [
        (
            outer_rr.mirror().lerp(outer_rl, ts.u_head),
            inner_rr.mirror().lerp(inner_rl, ts.u_head),
            lerp(-rig.ear_r, rig.ear_l, ts.u_head),
            lerp_color(ear_col_r, ear_col_l, ts.u_head),
        ),
        (
            outer_rl.mirror().lerp(outer_rr, ts.u_head),
            inner_rl.mirror().lerp(inner_rr, ts.u_head),
            lerp(-rig.ear_l, rig.ear_r, ts.u_head),
            lerp_color(ear_col_l, ear_col_r, ts.u_head),
        ),
    ];
    for (outer, _, ear_tilt, fill) in ear_pairs {
        let path = outer.to_path()?;
        cv.outlined(
            &path,
            fill,
            look.outline,
            LINE,
            ear_rot(outer.pivot(), ear_tilt),
        );
    }
    for (outer, inner, ear_tilt, _) in ear_pairs {
        let t = ear_rot(outer.pivot(), ear_tilt);
        let path = inner.to_path()?;
        cv.fill(&path, look.pink, t);
        draw_ear_tuft(cv, inner.pivot(), look, t);
    }

    let head_contour = head_contour_path_with_chub(rig.fur_puff, rig.physique.cheek_chub)?;
    cv.outlined(&head_contour, look.fur, look.outline, LINE, head_t);
    coat::draw_breed_head_markings(
        cv,
        &head_contour,
        head_t,
        ts.head_yaw,
        look,
        rig.physique.senior_silver,
    );
    if rig.fur_puff > 0.62 {
        draw_spiky_head_fur(cv, rig, look, head_t);
    }
    let face_dx = 5.0 * (ts.head_yaw - 1.0);

    let mut face_rig = *rig;
    face_rig.gaze_x = rig.gaze_screen_x;
    face_rig.eye_l = lerp(rig.eye_r, rig.eye_l, ts.u_head);
    face_rig.eye_r = lerp(rig.eye_l, rig.eye_r, ts.u_head);
    let face_t = Transform::from_translate(face_dx, 0.0).post_concat(head_t);
    draw_face_rig(cv, &face_rig, look, face_t, true)?;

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
