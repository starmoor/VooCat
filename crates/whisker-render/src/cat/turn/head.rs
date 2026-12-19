//! 转身过渡期间的头部、双耳、花纹与五官连续投影绘制。

use tiny_skia::Transform;
use whisker_core::pose::HEAD_CENTER;
use whisker_core::rig::RigPose;

use crate::canvas::{self, Canvas};

use super::super::coat;
use super::super::head::{
    INNER_EARS, OUTER_EARS, draw_ear_tuft, draw_face_rig, draw_zzz, head_contour_path_with_chub,
    scale_about,
};
use super::super::panic::draw_spiky_head_fur;
use super::super::{LINE, Look};
use super::geom::{EarQuad, TurnState, lerp, lerp_color, proj_x};

/// 按 `head_yaw` 先行转向绘制双耳、头轮廓、品种额纹、五官与睡眠 Zzz。
pub(super) fn draw_turning_head(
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
