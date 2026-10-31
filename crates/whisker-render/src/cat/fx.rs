//! 默认猫的地面扬尘、项圈、晕眩漩涡眼/星环与连续张嘴绘制。

use super::*;

/// 临时地面与落地扬尘特效：平时完全隐藏，落地/奔跑时浮现并在动画结束后柔和渐隐。
pub(super) fn draw_ground_fx(cv: &mut Canvas, rig: &RigPose, origin: (f32, f32)) {
    let t = Transform::from_translate(origin.0, origin.1);
    match rig.landing_surface {
        LandingSurface::Window => {
            if rig.ground_alpha > 0.01 {
                draw_window_landing_fx(cv, rig.ground_alpha.clamp(0.0, 1.0), t);
            }
            return;
        }
        LandingSurface::Ground => {}
    }
    if rig.ground_alpha > 0.01 {
        let a = rig.ground_alpha.clamp(0.0, 1.0);
        // 柔和的椭圆形虚拟地面台面 + 脚底接触阴影（浅色/深色桌面都清晰自然）
        if let Some(floor) = canvas::oval(24.0, 145.5, 168.0, 163.5) {
            cv.fill(&floor, rgba(0xC8_B8_A2, (145.0 * a) as u8), t);
            cv.stroke(&floor, rgba(0x6E_58_44, (135.0 * a) as u8), 1.8, t);
        }
        if let Some(shadow) = canvas::oval(46.0, 148.5, 146.0, 159.0) {
            cv.fill(&shadow, rgba(0x4A_36_26, (105.0 * a) as u8), t);
        }
    }
    if rig.landing_dust > 0.01 {
        let d = rig.landing_dust.clamp(0.0, 1.0);
        let spread = 1.0 - d;
        let fill_a = (d * 205.0) as u8;
        let rim_a = (d * 130.0) as u8;
        for side in [-1.0f32, 1.0] {
            for (reach, r) in [(36.0, 7.8), (52.0, 5.5), (65.0, 4.0)] {
                let cx = 96.0 + side * (reach + 16.0 * spread);
                let cy = 148.0 - 4.5 * spread - (r * 0.4);
                let rx = r * (1.2 + 0.45 * spread);
                let ry = r * (0.78 + 0.22 * spread);
                if let Some(puff) = canvas::oval(cx - rx, cy - ry, cx + rx, cy + ry) {
                    cv.fill(&puff, rgba(0xF0_E4_D2, fill_a), t);
                    cv.stroke(&puff, rgba(0x9E_88_70, rim_a), 1.3, t);
                }
            }
        }
    }
}

/// 窗顶轻落特效：中性冷灰细接触影线、窗缘微高光与沿 `y <= 149.5` 向外轻散的对称轻触弧，无泥土与扬尘。
fn draw_window_landing_fx(cv: &mut Canvas, a: f32, t: Transform) {
    let spread = (1.0 - a).clamp(0.0, 1.0);
    // 1. 紧贴窗顶边缘的纤细中性冷灰接触阴影（y = 149.0..151.6）
    if let Some(hairline) = canvas::oval(54.0 - 4.0 * spread, 149.0, 138.0 + 4.0 * spread, 151.6) {
        cv.fill(&hairline, rgba(0x28_34_44, (132.0 * a) as u8), t);
    }
    // 2. 极细窗缘冷白高光条，强化“轻点在光滑玻璃/金属窗框上”的质感
    let mut hi = PathBuilder::new();
    hi.move_to(60.0 - 3.0 * spread, 149.2);
    hi.line_to(132.0 + 3.0 * spread, 149.2);
    if let Some(hi) = hi.finish() {
        cv.stroke(&hi, rgba(0xEE_F4_FA, (165.0 * a) as u8), 1.2, t);
    }
    // 3. 左右对称向外轻扩的冷白/青灰轻触弧线，严格落在 y <= 149.5 避免盖到窗内标题栏
    let arc_a = (a * 215.0) as u8;
    let rim_a = (a * 165.0) as u8;
    for side in [-1.0f32, 1.0] {
        for (base_x, span_x, lift_y, width) in [(42.0, 14.0, 8.5, 1.8), (57.0, 10.0, 5.5, 1.3)] {
            let x0 = 96.0 + side * (base_x + 15.0 * spread);
            let x1 = x0 + side * span_x;
            let cx = (x0 + x1) * 0.5;
            let mut pb = PathBuilder::new();
            pb.move_to(x0, 149.0);
            pb.quad_to(cx, 149.0 - lift_y - 3.0 * spread, x1, 149.4 - lift_y * 0.45);
            if let Some(arc) = pb.finish() {
                cv.stroke(&arc, rgba(0x46_5C_74, rim_a), width + 1.8, t);
                cv.stroke(&arc, rgba(0xF2_F8_FF, arc_a), width, t);
            }
        }
    }
}

/// 脖子上的装饰品/项圈（纯精致饰品模型，不渲染文字，可扩展更换不同款式）。
pub(super) fn draw_collar_rig(cv: &mut Canvas, rig: &RigPose, look: &Look, body_t: Transform) {
    // 项圈贴合在颈部与下巴下方之间，随低头/躺卧自然跟随
    let nx = rig.neck[0] * 0.45 + rig.head[0] * 0.55;
    let ny = rig.head[1] + 29.0;
    let red = rgb(0xD9_48_4F);
    let gold = rgb(0xF5_C5_4A);
    let gold_hi = rgb(0xFF_EE_A8);

    // 弧形红项圈带子
    let mut band = PathBuilder::new();
    band.move_to(nx - 21.0, ny - 4.0);
    band.quad_to(nx, ny + 8.5, nx + 21.0, ny - 4.0);
    if let Some(band) = band.finish() {
        cv.stroke(&band, look.outline, 9.2, body_t);
        cv.stroke(&band, red, 5.2, body_t);
    }

    match rig.collar {
        Collar::None => {}
        Collar::FishTag => {
            // 小金环 + 精致小鱼吊坠（不渲染文字）
            if let Some(ring) = PathBuilder::from_circle(nx + 1.0, ny + 5.5, 2.6) {
                cv.outlined(&ring, gold_hi, look.outline, 1.5, body_t);
            }
            let cy = ny + 12.2;
            let cx = nx + 1.0;
            let mut fish = PathBuilder::new();
            fish.move_to(cx - 7.5, cy - 3.6);
            fish.line_to(cx - 4.2, cy);
            fish.line_to(cx - 7.5, cy + 3.6);
            fish.quad_to(cx - 5.2, cy, cx - 7.5, cy - 3.6);
            fish.close();
            if let Some(tail) = fish.finish()
                && let Some(body) = canvas::oval(cx - 4.8, cy - 4.6, cx + 8.2, cy + 4.6)
            {
                cv.outlined_union(&[&tail, &body], gold, look.outline, 1.7, body_t);
            }
            if let Some(shine) = canvas::oval(cx - 1.5, cy - 3.0, cx + 4.0, cy - 1.0) {
                cv.fill(&shine, gold_hi, body_t);
            }
        }
        Collar::Bell => {
            if let Some(bell) = PathBuilder::from_circle(nx + 1.0, ny + 9.5, 5.2) {
                cv.outlined(&bell, gold, look.outline, 1.7, body_t);
            }
            if let Some(shine) = PathBuilder::from_circle(nx - 0.8, ny + 7.8, 1.6) {
                cv.fill(&shine, gold_hi, body_t);
            }
        }
        Collar::Bowtie => {
            let cx = nx + 1.0;
            let cy = ny + 5.0;
            if let (Some(l), Some(r), Some(mid)) = (
                canvas::rounded_tri((cx - 12.0, cy - 5.5), (cx - 12.0, cy + 5.5), (cx, cy), 2.0),
                canvas::rounded_tri((cx + 12.0, cy - 5.5), (cx + 12.0, cy + 5.5), (cx, cy), 2.0),
                PathBuilder::from_circle(cx, cy, 3.4),
            ) {
                cv.outlined_union(&[&l, &r, &mid], red, look.outline, 1.7, body_t);
            }
        }
    }
}

/// 晕眩时的柔和漩涡眼：保留暖色虹膜底晕与微垂上眼睑，随 `dizzy_phase` 反向轻旋。
pub(super) fn draw_dizzy_eye(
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
pub(super) fn draw_dizzy_fx(cv: &mut Canvas, rig: &RigPose, look: &Look, head_t: Transform) {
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

/// 连续张嘴（供打哈欠及后续进食/喵叫/轻惊共用）：柔和猫唇上沿、深玫瑰红口腔、内卷粉舌与微露小虎牙。
pub(super) fn draw_open_mouth(cv: &mut Canvas, open: f32, look: &Look, head_t: Transform) {
    draw_open_mouth_with_tongue(cv, open, 0.0, look, head_t);
}

/// 连续张嘴并按需叠加卷出下唇的大哈欠粉舌；仅在大幅张嘴（`open > 0.50`）且 `tongue_out > 0.05` 时生效，避免影响喝水/咀嚼/普通哈欠。
pub(super) fn draw_open_mouth_with_tongue(
    cv: &mut Canvas,
    open: f32,
    tongue_out: f32,
    look: &Look,
    head_t: Transform,
) {
    let o = open.clamp(0.0, 1.0);
    if o <= 0.08 {
        return;
    }
    let curl = if tongue_out > 0.05 && o > 0.50 {
        (((tongue_out - 0.05) / 0.95) * ((o - 0.50) / 0.35)).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let cx = 134.0;
    let top_y = 83.4;
    let (rx, depth) = if curl > 0.0 {
        (
            4.8 + 6.4 * o + 1.2 * curl * o,
            2.6 + 12.2 * o + 1.4 * curl * o,
        )
    } else {
        (4.8 + 6.4 * o, 2.6 + 12.2 * o)
    };
    let bot_y = top_y + depth;
    let side_y = top_y + 1.8 + 1.6 * o;

    let mut mb = PathBuilder::new();
    mb.move_to(cx, top_y);
    mb.quad_to(cx + rx * 0.48, top_y - 0.6 + 1.0 * o, cx + rx, side_y);
    mb.cubic_to(
        cx + rx * 1.04,
        top_y + depth * 0.72,
        cx + rx * 0.52,
        bot_y,
        cx,
        bot_y,
    );
    mb.cubic_to(
        cx - rx * 0.52,
        bot_y,
        cx - rx * 1.04,
        top_y + depth * 0.72,
        cx - rx,
        side_y,
    );
    mb.quad_to(cx - rx * 0.48, top_y - 0.6 + 1.0 * o, cx, top_y);
    mb.close();
    let Some(mouth) = mb.finish() else {
        return;
    };

    cv.fill(&mouth, rgb(0x9E_3B_44), head_t);
    cv.clipped(&mouth, head_t, |layer| {
        let t_rx = rx * 0.78;
        let t_top = top_y + depth * (0.48 - 0.08 * o);
        let t_bot = bot_y + 2.2;
        if let Some(tongue) = canvas::oval(cx - t_rx, t_top, cx + t_rx, t_bot) {
            layer.fill(&tongue, look.pink, Transform::identity());
            let mut crease = PathBuilder::new();
            crease.move_to(cx, t_top + 1.0);
            crease.quad_to(cx - 0.6, (t_top + bot_y) * 0.5, cx, bot_y - 0.6);
            if let Some(c) = crease.finish() {
                layer.stroke(&c, rgb(0xD8_6B_67), 1.05, Transform::identity());
            }
        }
        let fang_w = ((o - 0.45) / 0.35).clamp(0.0, 1.0);
        if fang_w > 0.01 {
            let fh = 2.4 * fang_w;
            let fw = 1.45;
            for side in [-1.0f32, 1.0] {
                let fx = cx + side * rx * 0.52;
                let fy = top_y + 0.5;
                if let Some(fang) = canvas::rounded_tri(
                    (fx - fw, fy),
                    (fx + fw, fy),
                    (fx - side * 0.2, fy + fh),
                    0.55,
                ) {
                    layer.fill(&fang, rgba(0xFF_FA_F2, 240), Transform::identity());
                }
            }
        }
    });
    cv.stroke(&mouth, look.outline, 1.75, head_t);

    if curl > 0.05 {
        let tw = rx * (0.58 + 0.08 * curl);
        let base_y = bot_y - 3.8;
        let tip_x = cx + 0.8 * curl;
        let tip_y = bot_y + 3.0 * curl * o;
        let mut fill_pb = PathBuilder::new();
        fill_pb.move_to(cx - tw, base_y);
        fill_pb.cubic_to(
            cx - tw * 0.95,
            tip_y + 0.4,
            tip_x - tw * 0.55,
            tip_y + 1.0,
            tip_x,
            tip_y,
        );
        fill_pb.cubic_to(
            tip_x + tw * 0.65,
            tip_y + 0.6,
            cx + tw * 1.15,
            tip_y - 0.8,
            cx + tw,
            base_y,
        );
        fill_pb.close();
        if let Some(tip_fill) = fill_pb.finish() {
            cv.fill(&tip_fill, look.pink, head_t);
            if let Some(hi) = canvas::oval(
                tip_x - tw * 0.46,
                tip_y - 3.2 * curl,
                tip_x + tw * 0.46,
                tip_y - 0.8 * curl,
            ) {
                cv.fill(&hi, rgba(0xFF_C4_C8, (190.0 * curl) as u8), head_t);
            }
            let mut crease = PathBuilder::new();
            crease.move_to(cx, base_y - 1.2);
            crease.quad_to(
                cx + 0.5 * curl,
                (base_y + tip_y) * 0.5,
                tip_x - 0.2,
                tip_y - 1.4,
            );
            if let Some(c) = crease.finish() {
                cv.stroke(&c, rgb(0xD8_6B_67), 1.0, head_t);
            }
        }
        let mut rim_pb = PathBuilder::new();
        rim_pb.move_to(cx - tw, base_y + 1.0);
        rim_pb.cubic_to(
            cx - tw * 0.95,
            tip_y + 0.4,
            tip_x - tw * 0.55,
            tip_y + 1.0,
            tip_x,
            tip_y,
        );
        rim_pb.cubic_to(
            tip_x + tw * 0.65,
            tip_y + 0.6,
            cx + tw * 1.15,
            tip_y - 0.8,
            cx + tw,
            base_y + 1.0,
        );
        if let Some(rim) = rim_pb.finish() {
            cv.stroke(&rim, look.outline, 1.45, head_t);
        }
    }
}

/// 趴着睡着时头上飘三串 z。
pub(super) fn draw_zzz(cv: &mut Canvas, head_t: Transform) -> Option<()> {
    for (i, (x, y, size)) in [(176.0, 30.0, 6.0), (186.0, 16.0, 4.5), (192.0, 5.0, 3.2)]
        .iter()
        .enumerate()
    {
        let bob = ((i as f32) * 2.1).sin() * 1.5;
        let mut pb = PathBuilder::new();
        pb.move_to(x - size, y + bob - size * 0.5);
        pb.line_to(x + size, y + bob - size * 0.5);
        pb.line_to(x - size, y + bob + size * 0.5);
        pb.line_to(x + size, y + bob + size * 0.5);
        if let Some(z) = pb.finish() {
            cv.stroke(&z, rgba(0x4A_33_24, 150), 1.8, head_t);
        }
    }
    Some(())
}
