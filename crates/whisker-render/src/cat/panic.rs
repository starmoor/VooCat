//! 惊恐炸毛剪影的背/腹/头顶毛刺、狂奔风火轮残影与惊呼面部特效绘制。

use super::*;

/// 惊恐炸毛时沿真实躯干背脊曲线拱起一排自然连体的蓬松毛簇（无底边接缝与浮空细条）。
pub(super) fn draw_spiky_back_fur(cv: &mut Canvas, rig: &RigPose, look: &Look, body_t: Transform) {
    let t = ((rig.fur_puff - 0.45) / 0.55).clamp(0.0, 1.0);
    let amp = t * t * (3.0 - 2.0 * t);
    // 低于 0.12 时毛刺高度尚不及描边线宽，提前跳过并以平滑淡入避免低炸毛度下出现半透明虚影。
    let fade = ((amp - 0.12) * 3.2).clamp(0.0, 1.0);
    if fade <= 0.01 {
        return;
    }
    let alpha = (255.0 * fade) as u8;
    let fur_col = with_alpha(look.fur, alpha);
    let edge_col = with_alpha(look.outline, alpha);
    let cubics = body::torso_envelope_cubics(rig);
    let (c1, c2, end) = cubics.segs[0];
    let back_seg = [cubics.start, c1, c2, end];
    let w_scale = 0.55 + 0.45 * amp;
    for (i, u) in [0.44f32, 0.60, 0.76, 0.92].into_iter().enumerate() {
        let (pt, (inx, iny)) = body::sample_cubic_tail(&back_seg, u);
        // `segs[0]` 沿顺时针由臀部指向背脊，法线 `(-ty, tx)` 指向躯干内侧，取反得向外法线。
        let (nx, ny) = (-inx, -iny);
        let (tx, ty) = (iny, -inx);
        let frac = i as f32 / 3.0;
        let h = (8.5 + (1.0 - (frac - 0.5).abs() * 1.4) * 5.0) * amp;
        let lean = (-2.6 + (frac - 0.5) * 5.6) * amp;
        let half_w = 5.0 * w_scale;
        let tip = [pt[0] + nx * h + tx * lean, pt[1] + ny * h + ty * lean];
        let mid_h = h * 0.45;
        let ctrl_l = [
            pt[0] - tx * half_w * 0.5 + nx * mid_h,
            pt[1] - ty * half_w * 0.5 + ny * mid_h,
        ];
        let ctrl_r = [
            pt[0] + tx * half_w * 0.5 + nx * mid_h,
            pt[1] + ty * half_w * 0.5 + ny * mid_h,
        ];
        // 填充根部深入躯干内侧，避免任何倾角/炸毛度下与背脊轮廓脱离。
        let in_d = 3.8;
        let mut fill_pb = PathBuilder::new();
        fill_pb.move_to(
            pt[0] - tx * half_w - nx * in_d,
            pt[1] - ty * half_w - ny * in_d,
        );
        fill_pb.quad_to(ctrl_l[0], ctrl_l[1], tip[0], tip[1]);
        fill_pb.quad_to(
            ctrl_r[0],
            ctrl_r[1],
            pt[0] + tx * half_w - nx * in_d,
            pt[1] + ty * half_w - ny * in_d,
        );
        fill_pb.close();
        if let Some(fill_p) = fill_pb.finish() {
            cv.fill(&fill_p, fur_col, body_t);
        }
        // 只描外侧两条弧边，起止点紧贴背脊描边内缘，不封底边。
        let edge_w = half_w * 0.92;
        let mut edge_pb = PathBuilder::new();
        edge_pb.move_to(
            pt[0] - tx * edge_w - nx * 0.8,
            pt[1] - ty * edge_w - ny * 0.8,
        );
        edge_pb.quad_to(ctrl_l[0], ctrl_l[1], tip[0], tip[1]);
        edge_pb.quad_to(
            ctrl_r[0],
            ctrl_r[1],
            pt[0] + tx * edge_w - nx * 0.8,
            pt[1] + ty * edge_w - ny * 0.8,
        );
        if let Some(edge_p) = edge_pb.finish() {
            cv.stroke(&edge_p, edge_col, 2.2, body_t);
        }
    }
}

#[derive(Clone, Copy)]
struct SpikeStyle {
    in_d: f32,
    edge_w: f32,
    fill: Color,
    edge: Color,
}

/// 沿给定基点、外法线与半宽绘制一簇根部深入轮廓内的炸毛刺（无底边接缝与浮空虚影）。
fn draw_fur_spike(
    cv: &mut Canvas,
    base: (f32, f32),
    normal: (f32, f32),
    size: (f32, f32),
    style: SpikeStyle,
    t: Transform,
) {
    let (bx, by) = base;
    let (nx, ny) = normal;
    let (len, hw) = size;
    let (tx, ty) = (-ny, nx);
    let tip = (bx + nx * len, by + ny * len);
    let mut fb = PathBuilder::new();
    fb.move_to(
        bx - tx * hw - nx * style.in_d,
        by - ty * hw - ny * style.in_d,
    );
    fb.line_to(tip.0, tip.1);
    fb.line_to(
        bx + tx * hw - nx * style.in_d,
        by + ty * hw - ny * style.in_d,
    );
    fb.close();
    if let Some(p) = fb.finish() {
        cv.fill(&p, style.fill, t);
    }
    let mut eb = PathBuilder::new();
    eb.move_to(bx - tx * hw * 0.9 - nx * 0.6, by - ty * hw * 0.9 - ny * 0.6);
    eb.line_to(tip.0, tip.1);
    eb.line_to(bx + tx * hw * 0.9 - nx * 0.6, by + ty * hw * 0.9 - ny * 0.6);
    if let Some(e) = eb.finish() {
        cv.stroke(&e, style.edge, style.edge_w, t);
    }
}

fn high_puff_amp(fur_puff: f32) -> Option<(f32, u8)> {
    let t = ((fur_puff - 0.62) / 0.38).clamp(0.0, 1.0);
    let amp = t * t * (3.0 - 2.0 * t);
    let fade = ((amp - 0.10) * 3.2).clamp(0.0, 1.0);
    (fade > 0.01).then_some((amp, (255.0 * fade) as u8))
}

/// 高炸毛站姿时沿下腹弧向外生长蓬松毛刺（与背脊/瓶刷尾共同构成惊吓剪影）。
pub(super) fn draw_spiky_belly_fur(cv: &mut Canvas, rig: &RigPose, look: &Look, body_t: Transform) {
    if rig.sit_blend > 0.3 || rig.lie_blend > 0.3 || rig.dangle > 0.3 {
        return;
    }
    let Some((amp, alpha)) = high_puff_amp(rig.fur_puff) else {
        return;
    };
    let style = SpikeStyle {
        in_d: 2.6,
        edge_w: 1.9,
        fill: with_alpha(look.cream, alpha),
        edge: with_alpha(look.outline, alpha),
    };
    let cubics = body::torso_envelope_cubics(rig);
    let belly_seg = [
        cubics.segs[1].2,
        cubics.segs[2].0,
        cubics.segs[2].1,
        cubics.segs[2].2,
    ];
    for (i, u) in [0.24f32, 0.50, 0.76].into_iter().enumerate() {
        let (pt, (inx, iny)) = body::sample_cubic_tail(&belly_seg, u);
        let h = (5.8 + (1 - (i as i32 - 1).abs()) as f32 * 2.2) * amp;
        let hw = 3.8 * (0.65 + 0.35 * amp);
        draw_fur_spike(cv, (pt[0], pt[1]), (-inx, -iny), (h, hw), style, body_t);
    }
}

/// 高炸毛惊吓时头顶与双颊外侧的蓬松毛刺簇（根部深入头轮廓内，无悬浮断缝）。
pub(super) fn draw_spiky_head_fur(cv: &mut Canvas, rig: &RigPose, look: &Look, head_t: Transform) {
    let Some((amp, alpha)) = high_puff_amp(rig.fur_puff) else {
        return;
    };
    let style = SpikeStyle {
        in_d: 3.2,
        edge_w: 2.0,
        fill: with_alpha(look.fur, alpha),
        edge: with_alpha(look.outline, alpha),
    };
    let puff = rig.fur_puff * 2.4 + rig.physique.cheek_chub;
    let tufts = [
        ((118.0, 35.0), (-0.28, -0.96), 7.2, 3.8),
        ((129.0, 34.0), (0.0, -1.0), 8.6, 4.2),
        ((140.0, 35.0), (0.28, -0.96), 7.2, 3.8),
        ((89.5 - puff, 60.0), (-0.96, -0.26), 7.4, 3.8),
        ((89.5 - puff, 73.0), (-0.98, 0.18), 6.8, 3.6),
        ((168.5 + puff, 60.0), (0.96, -0.26), 7.4, 3.8),
        ((168.5 + puff, 73.0), (0.98, 0.18), 6.8, 3.6),
    ];
    for (base, normal, len, hw) in tufts {
        draw_fur_spike(cv, base, normal, (len * amp, hw), style, head_t);
    }
}

/// 汤姆猫式惊恐狂奔特效：脚下风火轮残影 + 身后速度线。
pub(super) fn draw_panic_run_fx(cv: &mut Canvas, rig: &RigPose, look: &Look, body_t: Transform) {
    let a = (rig.panic_run * 210.0).clamp(0.0, 235.0) as u8;
    for cx in [70.0f32, 112.0] {
        if let Some(wheel) = canvas::oval(cx - 19.0, 125.0, cx + 19.0, 152.0) {
            cv.stroke(&wheel, with_alpha(look.fur, a), 3.4, body_t);
        }
        if let Some(inner) = canvas::oval(cx - 13.0, 129.0, cx + 13.0, 148.0) {
            cv.stroke(
                &inner,
                with_alpha(look.stripe, (a as f32 * 0.78) as u8),
                2.2,
                body_t,
            );
        }
    }
    let mut lines = PathBuilder::new();
    for (x, y, len) in [(10.0, 82.0, 24.0), (4.0, 102.0, 30.0), (14.0, 122.0, 22.0)] {
        lines.move_to(x, y);
        lines.line_to(x + len, y);
    }
    if let Some(lines) = lines.finish() {
        cv.stroke(
            &lines,
            with_alpha(look.outline, (a as f32 * 0.8) as u8),
            2.2,
            body_t,
        );
    }
}

/// 高拉长「窜（Dart）」动感特效：机身后的水平速度线与后爪蹬地扬尘，呈现汤姆猫式飞窜张力。
pub(super) fn draw_dart_fx(cv: &mut Canvas, rig: &RigPose, look: &Look, body_t: Transform) {
    let dart = rig.dart_intensity();
    if dart <= 0.08 {
        return;
    }
    let line_a = (dart * 165.0).clamp(0.0, 185.0) as u8;
    let hi_a = (dart * 125.0).clamp(0.0, 145.0) as u8;
    let mut lines = PathBuilder::new();
    for (x, y, len) in [(7.0, 74.0, 22.0), (4.0, 96.0, 28.0), (11.0, 118.0, 20.0)] {
        let span = len * (0.55 + 0.45 * dart);
        lines.move_to(x, y);
        lines.line_to(x + span, y);
    }
    if let Some(lines) = lines.finish() {
        cv.stroke(&lines, with_alpha(look.outline, line_a), 2.0, body_t);
        cv.stroke(&lines, with_alpha(look.cream, hi_a), 1.0, body_t);
    }

    // 后爪蹬地拖尾扬尘（严格留在 192×192 安全边界内）
    let dust_a = (dart * 160.0).clamp(0.0, 175.0) as u8;
    let rim_a = (dart * 105.0).clamp(0.0, 120.0) as u8;
    for (cx, cy, rx, ry) in [
        (28.0, 146.5, 9.5, 5.2),
        (16.0, 143.0, 6.2, 3.8),
        (42.0, 148.0, 7.0, 4.0),
    ] {
        let s = 0.72 + 0.28 * dart;
        if let Some(puff) = canvas::oval(cx - rx * s, cy - ry * s, cx + rx * s, cy + ry * s) {
            cv.fill(&puff, rgba(0xEE_E2_CE, dust_a), body_t);
            cv.stroke(&puff, rgba(0x9E_88_70, rim_a), 1.1, body_t);
        }
    }
}

/// 惊吓面部特效：复用连续张嘴绘制惊呼大嘴、惊吓眉与头顶电击射线。
pub(super) fn draw_panic_face_fx(cv: &mut Canvas, rig: &RigPose, look: &Look, head_t: Transform) {
    fx::draw_open_mouth(cv, rig.mouth_open.max(0.82), look, head_t);
    let mut brows = PathBuilder::new();
    for (x0, y0, x1, y1) in [(108.0, 50.0, 121.0, 46.2), (160.0, 50.0, 147.0, 46.2)] {
        brows.move_to(x0, y0);
        brows.line_to(x1, y1);
    }
    if let Some(brows) = brows.finish() {
        cv.stroke(&brows, look.outline, 2.0, head_t);
    }
    let mut shock = PathBuilder::new();
    for (x0, y0, x1, y1) in [
        (82.0, 34.0, 72.0, 24.0),
        (176.0, 34.0, 186.0, 24.0),
        (129.0, 23.0, 129.0, 13.0),
    ] {
        shock.move_to(x0, y0);
        shock.line_to(x1, y1);
    }
    if let Some(shock) = shock.finish() {
        cv.stroke(&shock, rgb(0xF5_A6_23), 2.4, head_t);
    }
}
