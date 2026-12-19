//! 钻纸箱躲猫猫舞台道具（`PeekBox`）的双层手绘渲染：内腔后盖、前箱壁遮挡、箱口探爪与惊喜蹦出晃动。

use std::f32::consts::{PI, TAU};

use tiny_skia::{PathBuilder, Transform};
use whisker_core::stage_prop::{PeekBoxStage, PropLayer, PropPhase, decode_peek_box_param};

use crate::{
    canvas::{self, Canvas},
    cat::{Look, rgb, rgba, with_alpha},
};

use super::pop_transform;

/// 纸箱主体在 192×192 猫逻辑画布内的基准边界（居中留足左右与底部余量，确保零裁切）。
const BOX_L: f32 = 42.0;
const BOX_R: f32 = 150.0;
const BOX_T: f32 = 94.0;
const BOX_B: f32 = 156.0;
const BOX_MID_X: f32 = (BOX_L + BOX_R) * 0.5;

/// 按 `BehindCat` / `InFrontOfCat` 绘制钻纸箱躲猫猫瓦楞纸箱与三段互动演出特效。
pub(super) fn draw_peek_box(
    cv: &mut Canvas,
    look: &Look,
    phase: PropPhase,
    body_t: Transform,
    layer: PropLayer,
) -> Option<()> {
    let base_t = pop_transform(body_t, (BOX_MID_X, BOX_B), phase, 12.0);
    let (stage, u) = match phase {
        PropPhase::Active(p) => decode_peek_box_param(p),
        PropPhase::Entering(_) | PropPhase::Exiting(_) => (PeekBoxStage::Hide, 0.0),
    };
    let t = box_motion_transform(base_t, stage, u);

    match layer {
        PropLayer::BehindCat => draw_back_layer(cv, look, stage, u, t),
        PropLayer::InFrontOfCat => draw_front_layer(cv, look, stage, u, t),
        PropLayer::Mid => Some(()),
    }
}

/// 根据三段演出态施加纸箱弹性晃动（压扁回弹 + 轻摇），围绕底边中点锚定，保证落地稳固。
fn box_motion_transform(base: Transform, stage: PeekBoxStage, u: f32) -> Transform {
    let (sx, sy, rot_deg) = match stage {
        PeekBoxStage::Hide => {
            let breathe = (u * TAU).sin() * 0.012;
            (1.0 + breathe, 1.0 - breathe, 0.0)
        }
        PeekBoxStage::Swat => {
            let pulse = (u * PI).sin().max(0.0);
            (1.0 + 0.025 * pulse, 1.0 - 0.02 * pulse, 2.0 * pulse)
        }
        PeekBoxStage::Pop => {
            let damp = (1.0 - u).clamp(0.0, 1.0);
            let osc = (u * TAU * 2.2).sin() * damp;
            let squash = (u * PI * 2.5).sin() * damp;
            (1.0 + 0.085 * squash, 1.0 - 0.075 * squash, 4.5 * osc)
        }
    };
    if (sx - 1.0).abs() < 1e-4 && (sy - 1.0).abs() < 1e-4 && rot_deg.abs() < 1e-4 {
        return base;
    }
    Transform::from_translate(-BOX_MID_X, -BOX_B)
        .post_scale(sx, sy)
        .post_rotate(rot_deg)
        .post_translate(BOX_MID_X, BOX_B)
        .post_concat(base)
}

/// `BehindCat` 层：接地柔影、瓦楞纸箱内腔暗部、后翻盖，以及蹦出时的柔和暖金光晕衬底。
fn draw_back_layer(
    cv: &mut Canvas,
    look: &Look,
    stage: PeekBoxStage,
    u: f32,
    t: Transform,
) -> Option<()> {
    // 1. 接地柔和椭圆投影
    if let Some(shadow) = canvas::oval(BOX_L - 8.0, BOX_B - 5.5, BOX_R + 8.0, BOX_B + 7.5) {
        cv.fill(&shadow, rgba(0x2A_1E_14, 54), t);
    }

    // 2. 后翻盖（微向后敞开的梯形瓦楞盖板，蹦出阶段略微后仰）
    let back_lift = match stage {
        PeekBoxStage::Pop => 15.0 + 3.0 * (u * PI).sin(),
        _ => 12.5,
    };
    let mut back_flap = PathBuilder::new();
    back_flap.move_to(BOX_L + 3.0, BOX_T - 5.0);
    back_flap.line_to(BOX_L + 11.0, BOX_T - 5.0 - back_lift);
    back_flap.line_to(BOX_R - 11.0, BOX_T - 5.0 - back_lift);
    back_flap.line_to(BOX_R - 3.0, BOX_T - 5.0);
    back_flap.close();
    if let Some(bf) = back_flap.finish() {
        cv.outlined(&bf, rgb(0xBA_89_4F), look.outline, 1.9, t);
        let mut crease = PathBuilder::new();
        crease.move_to(BOX_L + 7.0, BOX_T - 6.0);
        crease.line_to(BOX_R - 7.0, BOX_T - 6.0);
        if let Some(cr) = crease.finish() {
            cv.stroke(&cr, rgba(0x6B_45_20, 110), 1.2, t);
        }
    }

    // 3. 纸箱内腔深暖棕背壁（衬托箱内小猫的毛色与立体纵深）
    let cavity = canvas::rounded_rect(BOX_L + 2.0, BOX_T - 6.0, BOX_R - 2.0, BOX_B, 3.0)?;
    cv.outlined(&cavity, rgb(0x88_5B_2F), look.outline, 2.0, t);
    if let Some(inner_shadow) =
        canvas::rounded_rect(BOX_L + 4.0, BOX_T - 4.0, BOX_R - 4.0, BOX_T + 14.0, 2.0)
    {
        cv.fill(&inner_shadow, rgba(0x4E_30_14, 105), t);
    }

    // 4. 惊喜蹦出阶段在猫后加一圈暖金微光弧，强化「哒哒！」的俏皮舞台感
    if stage == PeekBoxStage::Pop {
        let glow_a = ((1.0 - u * 0.65).clamp(0.15, 1.0) * 65.0) as u8;
        if let Some(halo) = canvas::oval(BOX_L + 10.0, 26.0, BOX_R - 10.0, 106.0) {
            cv.fill(&halo, rgba(0xFF_DF_7A, glow_a), t);
        }
    }
    Some(())
}

/// `InFrontOfCat` 层：前箱壁（自然遮挡猫下半身）、胶带/折痕/猫爪印、左右外翻耳、探爪与惊喜星芒。
fn draw_front_layer(
    cv: &mut Canvas,
    look: &Look,
    stage: PeekBoxStage,
    u: f32,
    t: Transform,
) -> Option<()> {
    // 1. 前箱壁主体（暖牛皮瓦楞纸，稳稳遮住猫胸腹与下肢，仅留箱口上方露耳朵与大眼睛）
    let front = canvas::rounded_rect(BOX_L, BOX_T, BOX_R, BOX_B, 4.0)?;
    cv.outlined(&front, rgb(0xDC_AD_72), look.outline, 2.2, t);

    // 2. 右侧立体暗面 + 顶边瓦楞纸厚度高光
    if let Some(shade) =
        canvas::rounded_rect(BOX_R - 15.0, BOX_T + 1.5, BOX_R - 1.5, BOX_B - 1.5, 2.5)
    {
        cv.fill(&shade, rgba(0xB6_84_4B, 145), t);
    }
    let mut top_hi = PathBuilder::new();
    top_hi.move_to(BOX_L + 4.0, BOX_T + 2.2);
    top_hi.line_to(BOX_R - 4.0, BOX_T + 2.2);
    if let Some(hi) = top_hi.finish() {
        cv.stroke(&hi, rgba(0xF8_E4_C0, 190), 1.6, t);
    }

    // 3. 瓦楞纸细腻横向压纹与底角折痕
    let mut corrugate = PathBuilder::new();
    for y in [BOX_T + 16.0, BOX_T + 31.0, BOX_T + 46.0] {
        corrugate.move_to(BOX_L + 8.0, y);
        corrugate.line_to(BOX_L + 26.0, y);
        corrugate.move_to(BOX_R - 24.0, y);
        corrugate.line_to(BOX_R - 10.0, y);
    }
    if let Some(cg) = corrugate.finish() {
        cv.stroke(&cg, rgba(0x9E_6E_3A, 78), 1.1, t);
    }

    // 4. 撕开感封箱胶带条（顶部居中）
    let mut tape = PathBuilder::new();
    tape.move_to(BOX_MID_X - 10.0, BOX_T + 1.2);
    tape.line_to(BOX_MID_X + 10.0, BOX_T + 1.2);
    tape.line_to(BOX_MID_X + 9.0, BOX_T + 17.5);
    tape.line_to(BOX_MID_X + 3.0, BOX_T + 15.5);
    tape.line_to(BOX_MID_X - 2.0, BOX_T + 18.2);
    tape.line_to(BOX_MID_X - 9.0, BOX_T + 16.0);
    tape.close();
    if let Some(tp) = tape.finish() {
        cv.fill(&tp, rgba(0xF6_E3_C2, 220), t);
        cv.stroke(&tp, rgba(0x9B_6F_3E, 105), 1.1, t);
    }

    // 5. 箱身手绘猫爪小印章
    draw_paw_stamp(cv, (BOX_MID_X, BOX_T + 37.5), t);

    // 6. 左右外折翻耳（蹦出阶段随冲击向外弹张更大角度）
    let flare = match stage {
        PeekBoxStage::Pop => 6.0 * (u * PI).sin().max(0.0),
        PeekBoxStage::Swat => 2.0 * (u * PI).sin().max(0.0),
        PeekBoxStage::Hide => 0.0,
    };
    draw_side_flaps(cv, look, flare, t);

    // 7. 阶段专属前景互动元素
    match stage {
        PeekBoxStage::Hide => {}
        PeekBoxStage::Swat => draw_swat_paw(cv, look, u, t),
        PeekBoxStage::Pop => draw_pop_sparkles(cv, look, u, t),
    }
    Some(())
}

/// 左右两侧外折纸箱翻耳（透视梯形 + 铰链折痕）。
fn draw_side_flaps(cv: &mut Canvas, look: &Look, flare: f32, t: Transform) {
    // 左翻耳
    let mut left_pb = PathBuilder::new();
    left_pb.move_to(BOX_L, BOX_T + 1.0);
    left_pb.line_to(BOX_L - 14.0 - flare, BOX_T + 11.0 - flare * 0.4);
    left_pb.line_to(BOX_L - 9.0 - flare * 0.7, BOX_T + 26.0 - flare * 0.2);
    left_pb.line_to(BOX_L + 1.0, BOX_T + 16.5);
    left_pb.close();
    if let Some(lp) = left_pb.finish() {
        cv.outlined(&lp, rgb(0xC9_97_5B), look.outline, 1.9, t);
    }

    // 右翻耳
    let mut right_pb = PathBuilder::new();
    right_pb.move_to(BOX_R, BOX_T + 1.0);
    right_pb.line_to(BOX_R + 14.0 + flare, BOX_T + 11.0 - flare * 0.4);
    right_pb.line_to(BOX_R + 9.0 + flare * 0.7, BOX_T + 26.0 - flare * 0.2);
    right_pb.line_to(BOX_R - 1.0, BOX_T + 16.5);
    right_pb.close();
    if let Some(rp) = right_pb.finish() {
        cv.outlined(&rp, rgb(0xC0_8E_52), look.outline, 1.9, t);
    }
}

/// `Swat` 阶段：从箱口右侧边缘探出拍人的小猫爪（毛色自适应 `look`）+ 俏皮弧形微动线。
fn draw_swat_paw(cv: &mut Canvas, look: &Look, u: f32, t: Transform) {
    let strike = (u * PI).sin().max(0.0);
    let base_x = BOX_R - 22.0;
    let base_y = BOX_T + 2.0;
    let tip_x = base_x + 15.0 + 13.0 * strike;
    let tip_y = base_y - 11.0 - 7.0 * strike;

    // 略带弧度的小猫前臂与毛绒爪端
    let mut arm = PathBuilder::new();
    arm.move_to(base_x - 3.0, base_y + 1.5);
    arm.quad_to(base_x + 6.0, base_y - 10.0, tip_x - 3.0, tip_y + 2.0);
    if let Some(ap) = arm.finish() {
        cv.stroke(&ap, look.outline, 15.0, t);
        cv.stroke(&ap, look.fur, 10.5, t);
    }

    // 奶油白袜毛绒小猫爪 + 粉嫩掌垫与三颗肉垫小豆
    if let Some(paw) = canvas::oval(tip_x - 8.5, tip_y - 7.0, tip_x + 8.5, tip_y + 7.0) {
        cv.outlined(&paw, look.cream, look.outline, 2.0, t);
    }
    if let Some(pad) = canvas::oval(tip_x - 3.2, tip_y - 0.8, tip_x + 3.6, tip_y + 4.0) {
        cv.fill(&pad, look.pink, t);
    }
    for (ox, oy) in [(-3.6, -3.2), (0.2, -4.2), (3.8, -2.8)] {
        if let Some(toe) = PathBuilder::from_circle(tip_x + ox, tip_y + oy, 1.5) {
            cv.fill(&toe, look.pink, t);
        }
    }

    // 爪尖外侧俏皮弧形微动线
    let line_a = (0.45 + 0.55 * strike).clamp(0.0, 1.0);
    let stroke_dark = rgba(0x52_36_22, (195.0 * line_a) as u8);
    let stroke_hi = rgba(0xFF_F7_E6, (220.0 * line_a) as u8);
    for (dx, dy, r) in [(12.0, -5.0, 7.0), (16.5, 1.0, 5.5)] {
        let sx = tip_x + dx;
        let sy = tip_y + dy;
        let mut arc = PathBuilder::new();
        arc.move_to(sx - r * 0.4, sy - r);
        arc.quad_to(sx + r * 0.65, sy, sx - r * 0.3, sy + r);
        if let Some(a) = arc.finish() {
            cv.stroke(&a, stroke_dark, 2.8, t);
            cv.stroke(&a, stroke_hi, 1.4, t);
        }
    }
}

/// `Pop` 阶段：箱口上方绽放的俏皮惊喜星芒与放射短线（全部收束在安全边距内，零裁切）。
fn draw_pop_sparkles(cv: &mut Canvas, look: &Look, u: f32, t: Transform) {
    let spread = (u * 1.15).clamp(0.0, 1.0);
    let fade = (1.0 - (u - 0.55).max(0.0) / 0.45).clamp(0.25, 1.0);
    let gold = rgba(0xFF_CC_48, (245.0 * fade) as u8);
    let coral = rgba(0xFF_85_7A, (235.0 * fade) as u8);
    let edge = with_alpha(look.outline, (210.0 * fade) as u8);

    // 4 枚错落四角星芒（左右对称点缀在箱口斜上方）
    let stars = [
        (34.0 - 6.0 * spread, 50.0 - 8.0 * spread, 7.5, gold),
        (158.0 + 6.0 * spread, 48.0 - 8.0 * spread, 7.5, gold),
        (28.0 - 4.0 * spread, 76.0 - 4.0 * spread, 5.2, coral),
        (164.0 + 4.0 * spread, 74.0 - 4.0 * spread, 5.2, coral),
    ];
    for (cx, cy, r, fill) in stars {
        if let Some(star) = four_point_star(cx, cy, r, r * 0.36) {
            cv.outlined(&star, fill, edge, 1.4, t);
        }
    }

    // 4 条俏皮放射短线
    let rays = [
        (46.0, 42.0, 38.0 - 4.0 * spread, 33.0 - 5.0 * spread),
        (146.0, 42.0, 154.0 + 4.0 * spread, 33.0 - 5.0 * spread),
        (38.0, 64.0, 29.0 - 4.0 * spread, 60.0 - 2.0 * spread),
        (154.0, 64.0, 163.0 + 4.0 * spread, 60.0 - 2.0 * spread),
    ];
    for (x0, y0, x1, y1) in rays {
        let mut pb = PathBuilder::new();
        pb.move_to(x0, y0);
        pb.line_to(x1, y1);
        if let Some(ray) = pb.finish() {
            cv.stroke(&ray, edge, 3.0, t);
            cv.stroke(&ray, gold, 1.6, t);
        }
    }
}

fn four_point_star(cx: f32, cy: f32, outer: f32, inner: f32) -> Option<tiny_skia::Path> {
    let mut pb = PathBuilder::new();
    pb.move_to(cx, cy - outer);
    pb.line_to(cx + inner, cy - inner);
    pb.line_to(cx + outer, cy);
    pb.line_to(cx + inner, cy + inner);
    pb.line_to(cx, cy + outer);
    pb.line_to(cx - inner, cy + inner);
    pb.line_to(cx - outer, cy);
    pb.line_to(cx - inner, cy - inner);
    pb.close();
    pb.finish()
}

fn draw_paw_stamp(cv: &mut Canvas, center: (f32, f32), t: Transform) {
    let (cx, cy) = center;
    let ink = rgba(0x88_58_28, 140);
    if let Some(pad) = canvas::oval(cx - 6.0, cy - 2.2, cx + 6.0, cy + 5.2) {
        cv.fill(&pad, ink, t);
    }
    for (ox, oy) in [(-5.4, -5.6), (0.0, -7.2), (5.4, -5.6)] {
        if let Some(toe) = PathBuilder::from_circle(cx + ox, cy + oy, 2.2) {
            cv.fill(&toe, ink, t);
        }
    }
}
