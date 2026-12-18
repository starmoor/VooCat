//! 默认猫的捂眼双前爪与坐姿抹脸舔爪前臂绘制。

use super::{Canvas, LINE, Look, PathBuilder, RigPose, Transform, canvas, with_alpha};

/// 输密码时举到眼前的双前爪。
pub(in crate::cat) fn draw_cover_paws_rig(
    cv: &mut Canvas,
    rig: &RigPose,
    look: &Look,
    head_local: Transform,
    origin: (f32, f32),
) -> Option<()> {
    let base_y = 112.0 - 46.0 * rig.cover_eyes;
    let peek_dx = 5.0 * rig.cover_peek;
    let peek_dy = 9.0 * rig.cover_peek;
    let paws = [
        (117.0 - peek_dx, base_y + peek_dy, -12.0),
        (151.0 + peek_dx, base_y + peek_dy, 12.0),
    ];
    for (cx, cy, tilt) in paws {
        let paw_t = canvas::rotate_about((cx, cy), tilt)
            .post_concat(head_local)
            .post_translate(origin.0, origin.1);
        let paw = canvas::rounded_rect(cx - 12.0, cy - 11.0, cx + 12.0, cy + 16.0, 10.0)?;
        cv.outlined(&paw, look.fur, look.outline, LINE, paw_t);
        if let Some(tip) = canvas::oval(cx - 8.5, cy - 8.5, cx + 8.5, cy + 2.5) {
            cv.fill(&tip, look.cream, paw_t);
        }
        let mut toes = PathBuilder::new();
        for dx in [-3.5, 3.5] {
            toes.move_to(cx + dx, cy - 9.5);
            toes.line_to(cx + dx, cy - 3.5);
        }
        if let Some(toes) = toes.finish() {
            cv.stroke(&toes, look.outline, 1.8, paw_t);
        }
    }
    Some(())
}

/// 坐姿抹脸舔爪时抬起的近侧前臂与白袜肉垫（前半凑到嘴边舔拭，后半绕耳畔顺颊抹下）。
pub(super) fn draw_face_groom_paw_rig(
    cv: &mut Canvas,
    rig: &RigPose,
    look: &Look,
    head_body: Transform,
    head_local: Transform,
    base: Transform,
    origin: (f32, f32),
) -> Option<()> {
    use std::f32::consts::{PI, TAU};
    let cycle = rig.lick_phase.rem_euclid(TAU);
    let smooth = |u: f32| {
        let t = u.clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    let seg = |a: (f32, f32, f32), b: (f32, f32, f32), u: f32| {
        let s = smooth(u);
        (
            a.0 + (b.0 - a.0) * s,
            a.1 + (b.1 - a.1) * s,
            a.2 + (b.2 - a.2) * s,
        )
    };
    let (k0, k_lick, k1, k_ear, k_eye, k_cheek) = (
        (114.0, 102.0, 22.0),
        (122.0, 96.5, 40.0),
        (114.0, 94.0, 30.0),
        (102.0, 55.0, 48.0),
        (115.0, 69.0, 34.0),
        (122.0, 88.0, 24.0),
    );
    let (pose_x, pose_y, pose_tilt) = if cycle < PI {
        let u = cycle / PI;
        if u < 0.5 {
            seg(k0, k_lick, u / 0.5)
        } else {
            seg(k_lick, k1, (u - 0.5) / 0.5)
        }
    } else {
        let v = (cycle - PI) / PI;
        if v < 0.30 {
            seg(k1, k_ear, v / 0.30)
        } else if v < 0.62 {
            seg(k_ear, k_eye, (v - 0.30) / 0.32)
        } else if v < 0.85 {
            seg(k_eye, k_cheek, (v - 0.62) / 0.23)
        } else {
            seg(k_cheek, k0, (v - 0.85) / 0.15)
        }
    };
    let blend = smooth(rig.face_groom);
    let cx = 118.0 + (pose_x - 118.0) * blend;
    let cy = 126.0 + (pose_y - 126.0) * blend;
    let tilt = pose_tilt * blend;

    // 前臂从近侧肩关节弯向手腕，保证歪头时爪尖贴脸且手臂不浮空。
    let mut wrist = tiny_skia::Point::from_xy(cx - 2.0, cy + 7.5);
    head_body.map_point(&mut wrist);
    let shoulder = (rig.legs[0].hip[0] - 15.0, rig.legs[0].hip[1] + 7.0);
    let elbow = (
        (shoulder.0 + wrist.x) * 0.5 - 9.0,
        (shoulder.1 + wrist.y) * 0.5 + 7.0,
    );
    let body_t = base.post_translate(origin.0, origin.1);
    let mut arm_pb = PathBuilder::new();
    arm_pb.move_to(shoulder.0, shoulder.1);
    arm_pb.quad_to(elbow.0, elbow.1, wrist.x, wrist.y);
    let arm = arm_pb.finish();

    let paw_t = canvas::rotate_about((cx, cy), tilt)
        .post_concat(head_local)
        .post_translate(origin.0, origin.1);
    let paw = canvas::rounded_rect(cx - 10.5, cy - 10.0, cx + 10.5, cy + 12.0, 9.5)?;
    // 先统一画描边再填毛色，消掉手腕处的深色接缝环并让肩根融进侧肩毛发。
    if let Some(arm) = &arm {
        cv.stroke(arm, look.outline, 10.6 + LINE * 2.0, body_t);
    }
    cv.stroke(&paw, look.outline, LINE * 2.0, paw_t);
    if let Some(arm) = &arm {
        cv.stroke(arm, look.fur, 10.6, body_t);
    }
    if let Some(cap) = canvas::oval(
        shoulder.0 - 4.5,
        shoulder.1 - 3.5,
        shoulder.0 + 8.8,
        shoulder.1 + 8.8,
    ) {
        cv.fill(&cap, look.fur, body_t);
    }
    cv.fill(&paw, look.fur, paw_t);
    if let Some(tip) = canvas::oval(cx - 8.2, cy - 8.5, cx + 8.2, cy + 3.5) {
        cv.fill(&tip, look.cream, paw_t);
    }
    if cycle < PI && rig.tongue_out > 0.05 {
        let pad_a = (150.0 * rig.tongue_out * blend).clamp(0.0, 175.0) as u8;
        if let Some(pad) = canvas::oval(cx - 3.2, cy - 1.2, cx + 3.2, cy + 3.0) {
            cv.fill(&pad, with_alpha(look.pink, pad_a), paw_t);
        }
    }
    let mut toes = PathBuilder::new();
    for dx in [-3.0, 3.0] {
        toes.move_to(cx + dx, cy - 9.0);
        toes.line_to(cx + dx, cy - 3.5);
    }
    if let Some(toes) = toes.finish() {
        cv.stroke(&toes, look.outline, 1.6, paw_t);
    }
    Some(())
}
