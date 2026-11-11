//! 默认猫的面部五官与表情绘制：三层猫眼、鼻头、情绪嘴型、粉色小舌头、腮红与胡须。

use super::{super::*, scale_about};

/// 三层猫眼 + 鼻头 + 微笑嘴 + 舔毛粉色小舌头 + 腮红 + 胡须。
pub(in crate::cat) fn draw_face_rig(
    cv: &mut Canvas,
    rig: &RigPose,
    look: &Look,
    head_t: Transform,
    draw_tongue: bool,
) -> Option<()> {
    let pupil_color = Color::from_rgba8(PUPIL_RGBA[0], PUPIL_RGBA[1], PUPIL_RGBA[2], PUPIL_RGBA[3]);
    let focused_down = rig.hind_antenna > 0.15 || (rig.face_groom > 0.05 && rig.tongue_out > 0.05);
    let expr_active =
        rig.brow_press.abs() > 1e-3 || rig.brow_tilt.abs() > 1e-3 || rig.lower_lid > 1e-3;
    let sides = [(117.0, rig.eye_l, -1.0f32), (151.0, rig.eye_r, 1.0f32)];
    for (ex, side, dir) in sides {
        let ey = 66.0;
        let eye_t = scale_about((ex, ey), rig.physique.eye_scale).post_concat(head_t);
        let open = (rig.eye_open * side).clamp(0.0, 1.0);
        if open < 0.12 {
            let mut pb = PathBuilder::new();
            pb.move_to(ex - 9.5, ey - 0.5);
            pb.quad_to(ex, ey + 7.0, ex + 9.5, ey - 0.5);
            let closed = pb.finish()?;
            cv.stroke(&closed, look.outline, 2.4, eye_t);
            continue;
        }
        if rig.dizzy > 0.25 && !focused_down {
            fx::draw_dizzy_eye(cv, (ex, ey), open, dir, rig, look, eye_t)?;
            continue;
        }
        let panic_eye = rig.emotion == Emotion::Panic && !focused_down;
        let ry = (if panic_eye { 13.8 } else { 12.2 }) * open;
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
            let rx = if panic_eye { 9.2 } else { 10.0 };
            canvas::oval(ex - rx, ey - ry, ex + rx, ey + ry)?
        };
        cv.outlined(
            &eye_shape,
            Color::from_rgba8(255, 255, 255, 255),
            look.outline,
            1.5,
            eye_t,
        );

        // 舔毛时视线大幅偏向左下方，紧紧盯住正在舔的大腿部位
        let (gx_mul, gy_mul) = if focused_down { (4.8, 4.4) } else { (3.2, 2.5) };
        let (px, py) = (ex + rig.gaze_x * gx_mul, ey + rig.gaze_y * gy_mul);
        let (iris_rx, iris_ry) = if panic_eye {
            (5.2, 7.0 * open)
        } else {
            (8.4, 10.6 * open)
        };
        let iris = canvas::oval(px - iris_rx, py - iris_ry, px + iris_rx, py + iris_ry)?;
        let iris_glow = (!panic_eye)
            .then(|| canvas::oval(px - 5.6, py + 2.2 * open, px + 5.6, py + 8.6 * open))
            .flatten();
        let pr = (if panic_eye { 4.2 } else { 4.9 }) * rig.pupil_scale;
        let pry = (if panic_eye { 5.4 } else { 7.6 }) * open * rig.pupil_scale.min(1.2);
        let pupil = canvas::oval(px - pr, py - pry, px + pr, py + pry)?;
        let gloss_big = canvas::oval(px - 4.4, py - 6.2 * open, px - 0.6, py - 2.2 * open)?;
        let gloss_small = canvas::oval(px + 2.0, py + 2.6 * open, px + 4.2, py + 4.8 * open)?;

        cv.clipped(&eye_shape, eye_t, |layer| {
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

        if expr_active && !focused_down {
            let rx = if panic_eye { 9.2 } else { 10.0 };
            draw_eye_expression_lids(cv, (ex, ey), (rx, ry), dir, rig, look, eye_t);
        } else {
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
                cv.stroke(&lash, look.outline, 2.3, eye_t);
            }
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
        Emotion::Panic => panic::draw_panic_face_fx(cv, rig, look, head_t),
        _ if mouth_opening => {
            fx::draw_open_mouth_with_tongue(cv, rig.mouth_open, rig.tongue_out, look, head_t)
        }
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

    // 左右各三根微弯胡须（眉眼通道非零时轻微联动胡须外端倾角；默认 0.0 零偏移）
    let whisker_dy = if expr_active {
        (-rig.brow_tilt * 1.8 + rig.brow_press * 0.8 - rig.lower_lid * 1.0).clamp(-2.8, 2.8)
    } else {
        0.0
    };
    let mut wb = PathBuilder::new();
    for (x0, y0, x1, y1) in [
        (108.0, 79.5, 90.0, 75.5),
        (108.0, 83.5, 90.0, 83.5),
        (108.5, 87.5, 92.0, 91.0),
        (160.0, 79.5, 178.0, 75.5),
        (160.0, 83.5, 178.0, 83.5),
        (159.5, 87.5, 176.0, 91.0),
    ] {
        let tip_y = if expr_active { y1 + whisker_dy } else { y1 };
        wb.move_to(x0, y0);
        wb.quad_to((x0 + x1) * 0.5, y0 - 1.8, x1, tip_y);
    }
    let whiskers = wb.finish()?;
    cv.stroke(&whiskers, with_alpha(look.outline, 170), 1.25, head_t);
    Some(())
}

/// 连续眉眼通道渲染：毛色上眼睑压眉/倾斜遮盖 + 好奇挑眉弧线 + 毛色下眼睑上推。
/// 仅在 `(brow_press, brow_tilt, lower_lid)` 任一非零时调用，保持默认路径 100% 零回归。
fn draw_eye_expression_lids(
    cv: &mut Canvas,
    (ex, ey): (f32, f32),
    (rx, ry): (f32, f32),
    dir: f32,
    rig: &RigPose,
    look: &Look,
    eye_t: Transform,
) {
    let press = rig.brow_press.max(0.0);
    let raise = (-rig.brow_press).max(0.0);
    let tilt = rig.brow_tilt;
    let low = rig.lower_lid.max(0.0);
    let has_upper_cover = press > 1e-3 || tilt.abs() > 1e-3;
    let eye_mask = canvas::oval(ex - rx - 1.4, ey - ry - 1.4, ex + rx + 1.4, ey + ry + 1.4);

    // 1. 上眼睑压迫与八字/倒八字倾斜（dir = -1 左眼，dir = +1 右眼；内眼角在 ex - dir * rx）
    let mut upper_lowest_y = ey - ry;
    if has_upper_cover {
        let tilt_dy = tilt * ry * 0.42;
        let base_drop = press * ry * 0.74;
        let inner_y = (ey - ry + base_drop + tilt_dy).clamp(ey - ry * 1.05, ey + ry * 0.45);
        let outer_y = (ey - ry + base_drop - tilt_dy).clamp(ey - ry * 1.05, ey + ry * 0.45);
        let mid_y = (inner_y + outer_y) * 0.5 - 1.2 * (1.0 - press * 0.6);
        upper_lowest_y = inner_y.max(outer_y).max(mid_y);

        let inner_x = ex - dir * (rx + 1.6);
        let outer_x = ex + dir * (rx + 1.6);
        let mut cover = PathBuilder::new();
        cover.move_to(inner_x, ey - ry - 2.8);
        cover.line_to(outer_x, ey - ry - 2.8);
        cover.line_to(outer_x, outer_y);
        cover.quad_to(ex, mid_y, inner_x, inner_y);
        cover.close();
        if let (Some(mask), Some(cover)) = (&eye_mask, cover.finish()) {
            cv.clipped(mask, eye_t, |layer| {
                layer.fill(&cover, look.fur, Transform::identity());
            });
        }

        let mut crease = PathBuilder::new();
        crease.move_to(ex - dir * (rx + 0.4), inner_y);
        crease.quad_to(ex, mid_y, ex + dir * (rx + 0.4), outer_y);
        if tilt <= 0.25 {
            crease.move_to(ex + dir * (rx - 0.2), outer_y);
            crease.line_to(ex + dir * (rx + 1.0), outer_y - 1.8);
        }
        if let Some(crease) = crease.finish() {
            cv.stroke(&crease, look.outline, 2.3, eye_t);
        }
    } else {
        // 无上睑压迫时保留标准上睫毛弧线
        let mut lash = PathBuilder::new();
        lash.move_to(ex - 9.8, ey - ry * 0.2);
        lash.quad_to(ex, ey - ry * 1.12, ex + 9.8, ey - ry * 0.2);
        lash.move_to(ex + dir * 9.6, ey - ry * 0.22);
        lash.line_to(ex + dir * 10.8, ey - ry * 0.42);
        if let Some(lash) = lash.finish() {
            cv.stroke(&lash, look.outline, 2.3, eye_t);
        }
    }

    // 2. 好奇挑眉弧线（brow_press < 0 时在眼眶上方浮出轻盈眉弧）
    if raise > 1e-3 {
        let lift = raise * 4.2;
        let brow_y = ey - ry - 2.2 - lift;
        let tilt_shift = tilt * 2.0;
        let mut brow = PathBuilder::new();
        brow.move_to(ex - dir * 6.4, brow_y + 0.8 + tilt_shift);
        brow.quad_to(
            ex + dir * 0.5,
            brow_y - 2.6 - lift * 0.35,
            ex + dir * 7.6,
            brow_y + 1.2 - tilt_shift,
        );
        if let Some(brow) = brow.finish() {
            cv.stroke(&brow, look.outline, 1.9, eye_t);
        }
    }

    // 3. 下眼睑上推（开心眯眼笑或半睁不耐烦），与上眼睑保留至少 2.5px 缝隙避免完全吞没瞳孔
    if low > 1e-3 {
        let min_edge_y = (upper_lowest_y + 2.5).min(ey + ry * 0.85);
        let edge_y = (ey + ry - low * ry * 0.62).max(min_edge_y);
        let arch_y = (edge_y - (1.8 + 2.0 * low)).max(upper_lowest_y + 1.2);
        let mut cover = PathBuilder::new();
        cover.move_to(ex - rx - 1.6, edge_y);
        cover.quad_to(ex, arch_y, ex + rx + 1.6, edge_y);
        cover.line_to(ex + rx + 1.6, ey + ry + 2.4);
        cover.line_to(ex - rx - 1.6, ey + ry + 2.4);
        cover.close();
        if let (Some(mask), Some(cover)) = (&eye_mask, cover.finish()) {
            cv.clipped(mask, eye_t, |layer| {
                layer.fill(&cover, look.fur, Transform::identity());
            });
        }
        let mut lower_line = PathBuilder::new();
        lower_line.move_to(ex - rx * 0.92, edge_y);
        lower_line.quad_to(ex, arch_y, ex + rx * 0.92, edge_y);
        if let Some(lower_line) = lower_line.finish() {
            cv.stroke(&lower_line, look.outline, 1.7, eye_t);
        }
    }
}

/// 粉色小舌头（圆润小巧，竖腿舔毛时向左下微卷贴近大腿毛）。
pub(super) fn draw_tongue_rig(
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
