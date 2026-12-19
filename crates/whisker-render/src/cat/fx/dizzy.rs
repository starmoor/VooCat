//! 默认猫晕眩状态的漩涡眼与头顶星环特效绘制。

use super::super::*;

/// 晕眩时的柔和漩涡眼：保留暖色虹膜底晕与微垂上眼睑，随 `dizzy_phase` 反向轻旋。
pub(in crate::cat) fn draw_dizzy_eye(
    cv: &mut Canvas,
    center: (f32, f32),
    open: f32,
    dir: f32,
    rig: &RigPose,
    look: &Look,
    head_t: Transform,
) -> Option<()> {
    let (ex, ey) = center;
    let ry = 12.2 * open;
    let w = rig.dizzy.clamp(0.0, 1.0);
    let eye_shape = canvas::oval(ex - 10.0, ey - ry, ex + 10.0, ey + ry)?;
    cv.outlined(
        &eye_shape,
        Color::from_rgba8(255, 255, 255, 255),
        look.outline,
        1.5,
        head_t,
    );
    let tint = canvas::oval(ex - 8.6, ey - ry * 0.9, ex + 8.6, ey + ry * 0.9);
    let mut sp = PathBuilder::new();
    let steps = 28usize;
    let turns = 1.65f32;
    let max_r = 6.9 * (0.72 + 0.28 * w);
    let y_scale = (open.max(0.55) * 0.92).min(1.0);
    for i in 0..=steps {
        let u = i as f32 / steps as f32;
        let theta = rig.dizzy_phase * dir + u * turns * std::f32::consts::TAU * dir;
        let r = 0.7 + u * max_r;
        let px = ex + theta.cos() * r;
        let py = ey + theta.sin() * r * y_scale;
        if i == 0 {
            sp.move_to(px, py);
        } else {
            sp.line_to(px, py);
        }
    }
    let spiral = sp.finish()?;
    let gloss = canvas::oval(ex - 4.6, ey - 5.2 * open, ex - 2.0, ey - 2.6 * open);
    let pupil_col = Color::from_rgba8(
        PUPIL_RGBA[0],
        PUPIL_RGBA[1],
        PUPIL_RGBA[2],
        (235.0 * (0.45 + 0.55 * w)) as u8,
    );
    cv.clipped(&eye_shape, head_t, |layer| {
        if let Some(t) = &tint {
            layer.fill(
                t,
                with_alpha(look.eye, (58.0 * w) as u8),
                Transform::identity(),
            );
        }
        layer.stroke(&spiral, pupil_col, 2.05, Transform::identity());
        if let Some(g) = &gloss {
            layer.fill(
                g,
                Color::from_rgba8(255, 255, 255, (150.0 * w) as u8),
                Transform::identity(),
            );
        }
    });
    let mut lash = PathBuilder::new();
    lash.move_to(ex - 9.8, ey - ry * 0.16);
    lash.quad_to(ex, ey - ry * 0.88, ex + 9.8, ey - ry * 0.16);
    if let Some(lash) = lash.finish() {
        cv.stroke(&lash, look.outline, 2.2, head_t);
    }
    Some(())
}

/// 头顶绕转的轻盈晕眩星环（带深色细描边以适配浅/深色桌面壁纸，坐姿下仍留出顶边余量）。
pub(in crate::cat) fn draw_dizzy_fx(
    cv: &mut Canvas,
    rig: &RigPose,
    look: &Look,
    head_t: Transform,
) {
    let w = rig.dizzy.clamp(0.0, 1.0);
    if w <= 0.02 {
        return;
    }
    let (cx, cy) = (128.0f32, 22.0f32);
    let (rx, ry) = (21.0f32, 4.9f32);
    let phase = rig.dizzy_phase;

    // 1. 后景两段轻扫椭圆弧，表现柔和旋转感而不显生硬。
    let arc_rim = with_alpha(look.outline, (125.0 * w) as u8);
    let arc_gold = rgba(0xFF_E0_70, (220.0 * w) as u8);
    for k in 0..2 {
        let start = phase + (k as f32) * std::f32::consts::PI;
        let span = 2.05f32;
        let mut pb = PathBuilder::new();
        for i in 0..=14 {
            let a = start + span * (i as f32 / 14.0);
            let x = cx + a.cos() * rx;
            let y = cy + a.sin() * ry;
            if i == 0 {
                pb.move_to(x, y);
            } else {
                pb.line_to(x, y);
            }
        }
        if let Some(arc) = pb.finish() {
            cv.stroke(&arc, arc_rim, 2.8, head_t);
            cv.stroke(&arc, arc_gold, 1.5, head_t);
        }
    }

    // 2. 两枚微光小圆点。
    for k in 0..2 {
        let a = phase + std::f32::consts::FRAC_PI_3 + (k as f32) * std::f32::consts::PI;
        let sx = cx + a.cos() * (rx + 1.5);
        let sy = cy + a.sin() * ry;
        let r = 1.35 * (0.65 + 0.35 * w);
        if let Some(dot) = PathBuilder::from_circle(sx, sy, r) {
            cv.outlined(
                &dot,
                rgba(0xFF_F4_C4, (230.0 * w) as u8),
                with_alpha(look.outline, (140.0 * w) as u8),
                0.9,
                head_t,
            );
        }
    }

    // 3. 三颗公转四角小星，按前后深度缩放并分两遍绘制保持遮挡次序。
    for front in [false, true] {
        for i in 0..3 {
            let a = phase + (i as f32) * (std::f32::consts::TAU / 3.0);
            let depth = (a.sin() + 1.0) * 0.5;
            if (depth >= 0.5) != front {
                continue;
            }
            let sx = cx + a.cos() * rx;
            let sy = cy + a.sin() * ry;
            let r_out = (3.2 + 1.5 * depth) * (0.65 + 0.35 * w);
            let r_in = r_out * 0.36;
            let tilt = a.cos() * 0.20;
            let alpha = ((175.0 + 70.0 * depth) * w).clamp(0.0, 245.0) as u8;
            let rim_alpha = ((150.0 + 75.0 * depth) * w).clamp(0.0, 225.0) as u8;
            if let Some(star) = four_point_star(sx, sy, r_out, r_in, tilt) {
                cv.outlined(
                    &star,
                    rgba(0xFF_D8_54, alpha),
                    with_alpha(look.outline, rim_alpha),
                    1.2,
                    head_t,
                );
            }
        }
    }
}

fn four_point_star(cx: f32, cy: f32, r_out: f32, r_in: f32, tilt: f32) -> Option<Path> {
    let mut pb = PathBuilder::new();
    for i in 0..8 {
        let a = tilt + (i as f32) * std::f32::consts::FRAC_PI_4;
        let r = if i % 2 == 0 { r_out } else { r_in };
        let x = cx + a.cos() * r;
        let y = cy + a.sin() * r;
        if i == 0 {
            pb.move_to(x, y);
        } else {
            pb.line_to(x, y);
        }
    }
    pb.close();
    pb.finish()
}
