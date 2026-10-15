//! 默认猫的地面扬尘、炸毛、奔跑特效、项圈、猫窝与键盘道具绘制。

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

/// 惊恐炸毛时背部拱起一排自然连体的蓬松毛簇（无底边接缝）。
pub(super) fn draw_spiky_back_fur(cv: &mut Canvas, rig: &RigPose, look: &Look, body_t: Transform) {
    let t = ((rig.fur_puff - 0.45) / 0.55).clamp(0.0, 1.0);
    let amp = t * t * (3.0 - 2.0 * t);
    let fade = (amp * 3.0).clamp(0.0, 1.0);
    if fade <= 0.01 {
        return;
    }
    let alpha = (255.0 * fade) as u8;
    let fur_col = with_alpha(look.fur, alpha);
    let edge_col = with_alpha(look.outline, alpha);
    let w_scale = 0.55 + 0.45 * amp;
    let x0 = rig.pelvis[0] - 6.0;
    let x1 = rig.chest[0] - 8.0;
    let y_top = rig.torso_back_arch + 2.5;
    for i in 0..4 {
        let u = i as f32 / 3.0;
        let bx = x0 + (x1 - x0) * u;
        let arch_y = y_top + (u - 0.5).powi(2) * 12.0;
        let h = (8.0 + (1.0 - (u - 0.5).abs() * 1.4) * 5.0) * amp;
        let lean = -3.0 + (u - 0.5) * 7.0;
        // 填充根部深入背部轮廓，与猫背毛色自然融为一体
        let mut fill_pb = PathBuilder::new();
        fill_pb.move_to(bx - 5.2 * w_scale, arch_y + 4.5);
        fill_pb.quad_to(bx - 2.5 * w_scale, arch_y - h * 0.45, bx + lean, arch_y - h);
        fill_pb.quad_to(
            bx + 2.8 * w_scale,
            arch_y - h * 0.45,
            bx + 5.2 * w_scale,
            arch_y + 4.5,
        );
        fill_pb.close();
        if let Some(fill_p) = fill_pb.finish() {
            cv.fill(&fill_p, fur_col, body_t);
        }
        // 只描外侧两条弧边，不封底边
        let mut edge_pb = PathBuilder::new();
        edge_pb.move_to(bx - 4.8 * w_scale, arch_y + 0.5);
        edge_pb.quad_to(bx - 2.5 * w_scale, arch_y - h * 0.45, bx + lean, arch_y - h);
        edge_pb.quad_to(
            bx + 2.8 * w_scale,
            arch_y - h * 0.45,
            bx + 4.8 * w_scale,
            arch_y + 0.5,
        );
        if let Some(edge_p) = edge_pb.finish() {
            cv.stroke(&edge_p, edge_col, 2.2, body_t);
        }
    }
}

/// 汤姆猫式惊恐狂奔特效：脚下风火轮残影 + 身后速度线。
pub(super) fn draw_panic_run_fx(cv: &mut Canvas, rig: &RigPose, look: &Look, body_t: Transform) {
    let a = (rig.panic_run * 210.0).clamp(0.0, 235.0) as u8;
    // 脚下风火轮旋转残影圈（暖橘 + 棕褐动感环，浅/深背景都清晰）
    for cx in [70.0f32, 112.0] {
        if let Some(wheel) = canvas::oval(cx - 19.0, 125.0, cx + 19.0, 152.0) {
            cv.stroke(&wheel, rgba(0xF0_A4_48, a), 3.4, body_t);
        }
        if let Some(inner) = canvas::oval(cx - 13.0, 129.0, cx + 13.0, 148.0) {
            cv.stroke(
                &inner,
                rgba(0x8C_55_28, (a as f32 * 0.78) as u8),
                2.2,
                body_t,
            );
        }
    }
    // 身后水平速度线
    let mut lines = PathBuilder::new();
    for (x, y, len) in [(10.0, 82.0, 24.0), (4.0, 102.0, 30.0), (14.0, 122.0, 22.0)] {
        lines.move_to(x, y);
        lines.line_to(x + len, y);
    }
    if let Some(lines) = lines.finish() {
        cv.stroke(
            &lines,
            rgba(0x47_30_22, (a as f32 * 0.8) as u8),
            2.2,
            body_t,
        );
    }
    let _ = look;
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

/// 猫窝：软边垫子加内圈高光，猫趴在上面睡。
pub(super) fn draw_nest(cv: &mut Canvas, look: &Look, body_t: Transform) -> Option<()> {
    let rim = canvas::oval(28.0, 118.0, 178.0, 158.0)?;
    let inner = canvas::oval(38.0, 125.0, 168.0, 152.0)?;
    let cushion = canvas::oval(48.0, 130.0, 158.0, 148.0);
    cv.outlined(&rim, rgb(0xD8_85_80), look.outline, LINE, body_t);
    cv.fill(&inner, rgb(0xF1_B4_AE), body_t);
    if let Some(c) = &cushion {
        cv.fill(c, rgb(0xF9_CF_CA), body_t);
    }
    Some(())
}

/// 小键盘：圆角底板加两排键帽。画在身体之后、前爪之前，爪子才像搭在键盘上。
pub(super) fn draw_keyboard(cv: &mut Canvas, look: &Look, body_t: Transform) -> Option<()> {
    let board = canvas::rounded_rect(104.0, 138.0, 176.0, 154.0, 4.0)?;
    cv.outlined(&board, rgb(0x64_74_8B), look.outline, 2.2, body_t);
    for row in 0..2 {
        for col in 0..6 {
            let (x, y) = (108.0 + col as f32 * 11.2, 141.5 + row as f32 * 6.0);
            if let Some(key) = canvas::rounded_rect(x, y, x + 8.6, y + 4.4, 1.2) {
                cv.fill(&key, rgb(0xF1_F5_F9), body_t);
            }
        }
    }
    Some(())
}
