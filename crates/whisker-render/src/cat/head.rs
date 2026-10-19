//! 默认猫的头部轮廓、双耳、捂眼肉垫、睡着符号与面部表情绘制。

use super::*;

/// 朝右稳态的左右外耳与内耳基准控制点（与 `turn` 模块共享唯一几何来源）。
pub(super) type EarSpec = ((f32, f32), (f32, f32), (f32, f32), f32);
pub(super) const OUTER_EARS: [EarSpec; 2] = [
    ((94.0, 56.0), (121.0, 36.0), (94.0, 14.0), -1.0),
    ((133.0, 34.0), (162.0, 50.0), (156.0, 11.0), 1.0),
];
pub(super) const INNER_EARS: [EarSpec; 2] = [
    ((101.0, 51.0), (117.0, 39.0), (100.0, 23.0), -0.6),
    ((138.0, 38.0), (154.0, 48.0), (151.0, 20.0), 0.6),
];

#[inline]
pub(super) fn midpoint(a: (f32, f32), b: (f32, f32)) -> (f32, f32) {
    ((a.0 + b.0) * 0.5, (a.1 + b.1) * 0.5)
}

/// 内耳根部的奶油色小绒毛团。
pub(super) fn draw_ear_tuft(cv: &mut Canvas, center: (f32, f32), look: &Look, t: Transform) {
    if let Some(tuft) = canvas::oval(
        center.0 - 4.5,
        center.1 - 2.5,
        center.0 + 4.5,
        center.1 + 3.5,
    ) {
        cv.fill(&tuft, look.cream, t);
    }
}

/// 裁在头轮廓内的额头虎斑、两颊细纹与吻部奶油毛；`yaw` 为 1.0 时对应朝右稳态。
pub(super) fn draw_head_markings(
    cv: &mut Canvas,
    head_contour: &Path,
    head_t: Transform,
    yaw: f32,
    look: &Look,
) {
    let mut hb = PathBuilder::new();
    for (x, len) in [(117.0, 12.0), (129.0, 14.5), (141.0, 12.0)] {
        hb.move_to(x - 0.8 * yaw, 33.5);
        hb.quad_to(x + 0.6 * yaw, 33.5 + len * 0.55, x - 0.4 * yaw, 33.5 + len);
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
    let face_dx = 5.0 * (yaw - 1.0);
    let muzzle = canvas::oval(113.0 + face_dx, 74.0, 155.0 + face_dx, 100.0);
    cv.clipped(head_contour, head_t, |layer| {
        if let Some(m) = &muzzle {
            layer.fill(m, look.cream, Transform::identity());
        }
        if let Some(marks) = &marks {
            layer.stroke(marks, look.stripe, 3.8, Transform::identity());
        }
    });
}

/// 有机猫头轮廓：额头柔和微平，两侧面颊丰满带软萌颊毛感，下巴圆润收口。
pub(super) fn head_contour_path(fur_puff: f32) -> Option<Path> {
    let puff = fur_puff * 2.4;
    let mut pb = PathBuilder::new();
    pb.move_to(129.0, 34.0);
    pb.cubic_to(151.0, 34.0, 167.0 + puff, 48.0, 168.5 + puff, 67.5);
    pb.cubic_to(170.0 + puff, 86.0, 156.0, 103.5, 129.0, 104.0);
    pb.cubic_to(102.0, 103.5, 88.0 - puff, 86.0, 89.5 - puff, 67.5);
    pb.cubic_to(91.0 - puff, 48.0, 107.0, 34.0, 129.0, 34.0);
    pb.close();
    pb.finish()
}

/// 有机叶形猫耳：外缘微鼓、内缘略收，耳尖圆润不生硬。
pub(super) fn ear_path(
    base_a: (f32, f32),
    base_b: (f32, f32),
    tip: (f32, f32),
    outward: f32,
) -> Option<Path> {
    let mut pb = PathBuilder::new();
    let mid_a = (
        (base_a.0 + tip.0) * 0.5 + outward * 4.5,
        (base_a.1 + tip.1) * 0.5 - 2.0,
    );
    let mid_b = (
        (base_b.0 + tip.0) * 0.5 - outward * 1.5,
        (base_b.1 + tip.1) * 0.5 - 3.5,
    );
    pb.move_to(base_a.0, base_a.1);
    pb.quad_to(mid_a.0, mid_a.1, tip.0, tip.1);
    pb.quad_to(mid_b.0, mid_b.1, base_b.0, base_b.1);
    pb.close();
    pb.finish()
}

/// 头部绘制：局部坐标系仍以 `HEAD_CENTER` 为基准，先平移/旋转到 `rig.head` 与 `rig.head_tilt`。
pub(super) fn draw_head_rig(
    cv: &mut Canvas,
    rig: &RigPose,
    look: &Look,
    base: Transform,
    origin: (f32, f32),
) -> Option<()> {
    // 必须先在朝右局部空间完成平移与歪头，最后再 post_concat(base) 镜像，否则朝左时支点错位（见 ARCHITECTURE.md §10）。
    let head_body =
        Transform::from_translate(rig.head[0] - HEAD_CENTER.0, rig.head[1] - HEAD_CENTER.1)
            .post_concat(canvas::rotate_about(
                (rig.head[0], rig.head[1]),
                rig.head_tilt,
            ));
    let head_local = head_body.post_concat(base);
    let head_t = head_local.post_translate(origin.0, origin.1);
    let ear_rot = |pivot: (f32, f32), tilt: f32| {
        canvas::rotate_about(pivot, tilt)
            .post_concat(head_local)
            .post_translate(origin.0, origin.1)
    };
    // 有机叶形双耳在头后绘制，头轮廓盖住耳根。
    let tilts = [rig.ear_l, rig.ear_r];
    let ear_pivots = OUTER_EARS.map(|(a, b, _, _)| midpoint(a, b));
    for (((a, b, tip, outward), tilt), pivot) in OUTER_EARS.into_iter().zip(tilts).zip(ear_pivots) {
        let ear_t = ear_rot(pivot, tilt);
        let outer = ear_path(a, b, tip, outward)?;
        cv.outlined(&outer, look.fur, look.outline, LINE, ear_t);
    }
    for (((a, b, tip, outward), tilt), pivot) in INNER_EARS.into_iter().zip(tilts).zip(ear_pivots) {
        let ear_t = ear_rot(pivot, tilt);
        let inner = ear_path(a, b, tip, outward)?;
        cv.fill(&inner, look.pink, ear_t);
        draw_ear_tuft(cv, midpoint(a, b), look, ear_t);
    }

    let head_contour = head_contour_path(rig.fur_puff)?;
    cv.outlined(&head_contour, look.fur, look.outline, LINE, head_t);
    draw_head_markings(cv, &head_contour, head_t, 1.0, look);

    let defer_tongue = rig.face_groom > 0.05
        && rig.cover_eyes <= 0.05
        && rig.tongue_out > 0.05
        && rig.mouth_open <= 0.08;
    draw_face_rig(cv, rig, look, head_t, !defer_tongue)?;
    if rig.cover_eyes > 0.05 {
        draw_cover_paws_rig(cv, rig, look, head_local, origin)?;
    } else if rig.face_groom > 0.05 {
        draw_face_groom_paw_rig(cv, rig, look, head_body, head_local, base, origin)?;
        if defer_tongue {
            draw_tongue_rig(cv, rig, look, head_t, false);
        }
    }
    if rig.lie_blend > 0.7 && rig.eye_open < 0.2 {
        draw_zzz(cv, head_t)?;
    } else if rig.dizzy > 0.02 && rig.cover_eyes <= 0.35 {
        fx::draw_dizzy_fx(cv, rig, look, head_t);
    }
    Some(())
}

/// 输密码时举到眼前的双前爪。
pub(super) fn draw_cover_paws_rig(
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
fn draw_face_groom_paw_rig(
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

/// 趴着睡着时头上飘三串 z。
pub(super) fn draw_zzz(cv: &mut Canvas, head_t: Transform) -> Option<()> {
    let t = head_t;
    for (i, (x, y, size)) in [(176.0, 30.0, 6.0), (186.0, 16.0, 4.5), (192.0, 5.0, 3.2)]
        .iter()
        .enumerate()
    {
        let phase = (i as f32) * 2.1;
        let bob = phase.sin() * 1.5;
        let mut pb = PathBuilder::new();
        pb.move_to(x - size, y + bob - size * 0.5);
        pb.line_to(x + size, y + bob - size * 0.5);
        pb.line_to(x - size, y + bob + size * 0.5);
        pb.line_to(x + size, y + bob + size * 0.5);
        if let Some(z) = pb.finish() {
            cv.stroke(&z, rgba(0x4A_33_24, 150), 1.8, t);
        }
    }
    Some(())
}

/// 三层猫眼 + 鼻头 + 微笑嘴 + 舔毛粉色小舌头 + 腮红 + 胡须。
pub(super) fn draw_face_rig(
    cv: &mut Canvas,
    rig: &RigPose,
    look: &Look,
    head_t: Transform,
    draw_tongue: bool,
) -> Option<()> {
    let pupil_color = Color::from_rgba8(PUPIL_RGBA[0], PUPIL_RGBA[1], PUPIL_RGBA[2], PUPIL_RGBA[3]);
    let focused_down = rig.hind_antenna > 0.15 || (rig.face_groom > 0.05 && rig.tongue_out > 0.05);
    let sides = [(117.0, rig.eye_l, -1.0f32), (151.0, rig.eye_r, 1.0f32)];
    for (ex, side, dir) in sides {
        let ey = 66.0;
        let open = (rig.eye_open * side).clamp(0.0, 1.0);
        if open < 0.12 {
            let mut pb = PathBuilder::new();
            pb.move_to(ex - 9.5, ey - 0.5);
            pb.quad_to(ex, ey + 7.0, ex + 9.5, ey - 0.5);
            let closed = pb.finish()?;
            cv.stroke(&closed, look.outline, 2.4, head_t);
            continue;
        }
        if rig.dizzy > 0.25 && !focused_down {
            fx::draw_dizzy_eye(cv, (ex, ey), open, dir, rig, look, head_t)?;
            continue;
        }
        let ry = 12.2 * open;
        // 舔毛时用杏仁形下垂眼眶（上缘自然低垂，无多余圆形眼眶线），呈现专注低头神态
        let eye_shape = if focused_down {
            let mut eb = PathBuilder::new();
            eb.move_to(ex - 9.8, ey - ry * 0.12);
            eb.quad_to(ex, ey - ry * 0.52, ex + 9.8, ey - ry * 0.18);
            eb.cubic_to(
                ex + 10.0,
                ey + ry * 0.85,
                ex + 4.5,
                ey + ry * 1.12,
                ex,
                ey + ry * 1.12,
            );
            eb.cubic_to(
                ex - 4.5,
                ey + ry * 1.12,
                ex - 10.0,
                ey + ry * 0.85,
                ex - 9.8,
                ey - ry * 0.12,
            );
            eb.close();
            eb.finish()?
        } else {
            canvas::oval(ex - 10.0, ey - ry, ex + 10.0, ey + ry)?
        };
        cv.outlined(
            &eye_shape,
            Color::from_rgba8(255, 255, 255, 255),
            look.outline,
            1.5,
            head_t,
        );

        // 舔毛时视线大幅偏向左下方，紧紧盯住正在舔的大腿部位
        let (gx_mul, gy_mul) = if focused_down { (4.8, 4.4) } else { (3.2, 2.5) };
        let (px, py) = (ex + rig.gaze_x * gx_mul, ey + rig.gaze_y * gy_mul);
        let iris = canvas::oval(px - 8.4, py - 10.6 * open, px + 8.4, py + 10.6 * open)?;
        let iris_glow = canvas::oval(px - 5.6, py + 2.2 * open, px + 5.6, py + 8.6 * open);
        let pr = 4.9 * rig.pupil_scale;
        let pry = 7.6 * open * rig.pupil_scale.min(1.2);
        let pupil = canvas::oval(px - pr, py - pry, px + pr, py + pry)?;
        let gloss_big = canvas::oval(px - 4.4, py - 6.2 * open, px - 0.6, py - 2.2 * open)?;
        let gloss_small = canvas::oval(px + 2.0, py + 2.6 * open, px + 4.2, py + 4.8 * open)?;

        cv.clipped(&eye_shape, head_t, |layer| {
            layer.fill(&iris, look.eye, Transform::identity());
            if let Some(glow) = &iris_glow {
                layer.fill(
                    glow,
                    Color::from_rgba8(255, 255, 255, 64),
                    Transform::identity(),
                );
            }
            layer.fill(&pupil, pupil_color, Transform::identity());
            layer.fill(
                &gloss_big,
                Color::from_rgba8(255, 255, 255, 245),
                Transform::identity(),
            );
            layer.fill(
                &gloss_small,
                Color::from_rgba8(255, 255, 255, 185),
                Transform::identity(),
            );
        });

        let mut lash = PathBuilder::new();
        if focused_down {
            lash.move_to(ex - 10.2, ey - ry * 0.12);
            lash.quad_to(ex, ey - ry * 0.56, ex + 10.2, ey - ry * 0.18);
        } else {
            lash.move_to(ex - 9.8, ey - ry * 0.2);
            lash.quad_to(ex, ey - ry * 1.12, ex + 9.8, ey - ry * 0.2);
            lash.move_to(ex + dir * 9.6, ey - ry * 0.22);
            lash.line_to(ex + dir * 10.8, ey - ry * 0.42);
        }
        if let Some(lash) = lash.finish() {
            cv.stroke(&lash, look.outline, 2.3, head_t);
        }
    }

    // 软粉小鼻头 + 鼻尖微高光
    let nose = canvas::rounded_tri((129.5, 77.5), (138.5, 77.5), (134.0, 83.2), 2.1)?;
    cv.outlined(&nose, rgb(0xF0_8A_7E), look.outline, 1.7, head_t);
    if let Some(dot) = canvas::oval(131.5, 78.4, 134.0, 79.8) {
        cv.fill(&dot, Color::from_rgba8(255, 255, 255, 180), head_t);
    }

    let mouth_opening = rig.mouth_open > 0.08 && rig.emotion != Emotion::Panic;
    if draw_tongue && rig.tongue_out > 0.05 && !mouth_opening {
        draw_tongue_rig(cv, rig, look, head_t, focused_down);
    }

    // 按情绪绘制嘴巴与面部特效
    match rig.emotion {
        Emotion::Panic => {
            // 惊恐张大的 O/波浪惊呼嘴 + 惊吓眉 + 头顶惊吓射线
            if let Some(open_mouth) = canvas::oval(127.5, 84.0, 140.5, 95.5) {
                cv.outlined(&open_mouth, rgb(0xC9_5B_5B), look.outline, 1.9, head_t);
            }
            let mut brows = PathBuilder::new();
            brows.move_to(108.0, 50.5);
            brows.line_to(121.0, 47.0);
            brows.move_to(160.0, 50.5);
            brows.line_to(147.0, 47.0);
            if let Some(brows) = brows.finish() {
                cv.stroke(&brows, look.outline, 2.0, head_t);
            }
            // 头顶四周惊吓电击射线
            let mut shock = PathBuilder::new();
            for (x0, y0, x1, y1) in [
                (82.0, 34.0, 72.0, 24.0),
                (176.0, 34.0, 186.0, 24.0),
                (129.0, 24.0, 129.0, 13.0),
            ] {
                shock.move_to(x0, y0);
                shock.line_to(x1, y1);
            }
            if let Some(shock) = shock.finish() {
                cv.stroke(&shock, rgb(0xF5_A6_23), 2.4, head_t);
            }
        }
        _ if mouth_opening => fx::draw_open_mouth(cv, rig.mouth_open, look, head_t),
        Emotion::Happy => {
            // 开心上扬大笑 ω 嘴
            let mut mb = PathBuilder::new();
            mb.move_to(134.0, 83.2);
            mb.quad_to(128.5, 92.2, 121.5, 85.5);
            mb.move_to(134.0, 83.2);
            mb.quad_to(139.5, 92.2, 146.5, 85.5);
            if let Some(mouth) = mb.finish() {
                cv.stroke(&mouth, look.outline, 1.9, head_t);
            }
        }
        Emotion::Neutral | Emotion::Curious | Emotion::Sleepy => {
            // 柔和 ω 微笑嘴
            let mut mb = PathBuilder::new();
            mb.move_to(134.0, 83.6);
            mb.quad_to(129.0, 91.0, 123.0, 86.2);
            mb.move_to(134.0, 83.6);
            mb.quad_to(139.0, 91.0, 145.0, 86.2);
            if let Some(mouth) = mb.finish() {
                cv.stroke(&mouth, look.outline, 1.8, head_t);
            }
        }
    }

    // 暖粉腮红
    let blush_mult = if rig.emotion == Emotion::Happy {
        1.35
    } else {
        1.0
    };
    let blush = with_alpha(
        look.blush,
        (118.0 * rig.blush * blush_mult).clamp(0.0, 200.0) as u8,
    );
    for (l, r) in [(100.0, 113.0), (155.0, 168.0)] {
        if let Some(cheek) = canvas::oval(l, 76.0, r, 85.0) {
            cv.fill(&cheek, blush, head_t);
        }
    }

    // 左右各三根微弯胡须
    let mut wb = PathBuilder::new();
    for (x0, y0, x1, y1) in [
        (108.0, 79.5, 90.0, 75.5),
        (108.0, 83.5, 90.0, 83.5),
        (108.5, 87.5, 92.0, 91.0),
        (160.0, 79.5, 178.0, 75.5),
        (160.0, 83.5, 178.0, 83.5),
        (159.5, 87.5, 176.0, 91.0),
    ] {
        wb.move_to(x0, y0);
        wb.quad_to((x0 + x1) * 0.5, y0 - 1.8, x1, y1);
    }
    let whiskers = wb.finish()?;
    cv.stroke(&whiskers, rgba(0x47_30_22, 170), 1.25, head_t);
    Some(())
}

/// 粉色小舌头（圆润小巧，竖腿舔毛时向左下微卷贴近大腿毛）。
fn draw_tongue_rig(
    cv: &mut Canvas,
    rig: &RigPose,
    look: &Look,
    head_t: Transform,
    focused_down: bool,
) {
    let lap = rig.lick_phase.sin() * 2.0;
    let reach = if focused_down {
        (5.0 + 3.4 * rig.tongue_out + lap * 0.45).max(2.5)
    } else {
        (5.5 + 4.0 * rig.tongue_out + lap * 0.5).max(2.5)
    };
    let lean_left = if focused_down {
        8.0
    } else if rig.face_groom > 0.05 {
        5.5
    } else {
        4.0
    };
    let tip_x = 129.5 - lean_left * rig.tongue_out + lap * 0.35;
    let tip_y = 87.0 + reach;
    let mut tb = PathBuilder::new();
    tb.move_to(129.2, 86.2);
    tb.cubic_to(
        125.0 - lean_left * 0.25,
        88.0 + reach * 0.5,
        tip_x - 3.6,
        tip_y,
        tip_x,
        tip_y,
    );
    tb.cubic_to(tip_x + 4.6, tip_y, 136.8, 88.5 + reach * 0.45, 136.8, 86.2);
    tb.close();
    if let Some(tongue) = tb.finish() {
        cv.outlined(&tongue, look.pink, look.outline, 1.5, head_t);
        let mut crease = PathBuilder::new();
        crease.move_to(133.0, 87.0);
        crease.quad_to(
            131.0 - lean_left * 0.2,
            87.0 + reach * 0.45,
            tip_x + 0.6,
            tip_y - 1.6,
        );
        if let Some(crease) = crease.finish() {
            cv.stroke(&crease, rgb(0xD8_6B_67), 1.1, head_t);
        }
    }
}
