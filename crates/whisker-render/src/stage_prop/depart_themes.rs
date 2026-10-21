//! 退出演出可选主题（猫窝 `DepartBed`、瓦楞纸箱 `DepartBox`）的分层手绘渲染。

use tiny_skia::{PathBuilder, Transform};
use whisker_core::{
    depart::DOOR_CAT_HIDDEN_PELVIS_X,
    rig::RigPose,
    stage_prop::{PropLayer, PropPhase},
};

use crate::{
    canvas::{self, Canvas},
    cat::{LINE, Look, rgb, rgba},
};

use super::pop_transform;

const BOX_L: f32 = 94.0;
const BOX_R: f32 = 162.0;
const BOX_T: f32 = 84.0;
const BOX_B: f32 = 152.0;
const BOX_MID_X: f32 = (BOX_L + BOX_R) * 0.5;

/// 暖绒毛毡猫窝退出主题：`BehindCat` 画柔影、后圈与软垫，`InFrontOfCat` 画前圈与轻盖小毯。
pub(super) fn draw_depart_bed(
    cv: &mut Canvas,
    rig: &RigPose,
    look: &Look,
    phase: PropPhase,
    body_t: Transform,
    layer: PropLayer,
) -> Option<()> {
    let t = pop_transform(body_t, (108.0, 152.0), phase, 10.0);
    let tuck = match phase {
        PropPhase::Entering(_) => 0.0,
        PropPhase::Active(p) => p.clamp(0.0, 1.0),
        PropPhase::Exiting(_) => 1.0,
    };
    let cat_tucked = rig.pelvis[0] > DOOR_CAT_HIDDEN_PELVIS_X;

    match layer {
        PropLayer::BehindCat => {
            if let Some(shadow) = canvas::oval(26.0, 146.0, 184.0, 162.0) {
                cv.fill(&shadow, rgba(0x2A_20_1A, 46), t);
            }
            let outer = canvas::oval(30.0, 114.0, 180.0, 158.0)?;
            let inner = canvas::oval(41.0, 122.0, 169.0, 151.0)?;
            let cushion = canvas::oval(50.0, 127.0, 160.0, 147.0);
            cv.outlined(&outer, rgb(0xD8_85_80), look.outline, LINE, t);
            cv.fill(&inner, rgb(0xF1_B4_AE), t);
            if let Some(c) = &cushion {
                cv.fill(c, rgb(0xF9_CF_CA), t);
            }
            // 后沿手绘毛毡绗缝虚线装饰
            let mut stitch = PathBuilder::new();
            for (x0, y0, x1, y1) in [
                (64.0, 119.5, 74.0, 118.4),
                (96.0, 117.5, 112.0, 117.5),
                (136.0, 118.4, 146.0, 119.5),
            ] {
                stitch.move_to(x0, y0);
                stitch.line_to(x1, y1);
            }
            if let Some(st) = stitch.finish() {
                cv.stroke(&st, rgba(0xFF_EE_E6, 175), 1.4, t);
            }
            Some(())
        }
        PropLayer::InFrontOfCat => {
            // 猫窝前侧软边唇沿：柔和包住猫身下缘，呈现真正陷进猫窝里的层次感。
            let mut lip = PathBuilder::new();
            lip.move_to(35.0, 138.0);
            lip.cubic_to(56.0, 152.0, 154.0, 152.0, 175.0, 138.0);
            lip.cubic_to(164.0, 159.5, 46.0, 159.5, 35.0, 138.0);
            lip.close();
            if let Some(lp) = lip.finish() {
                cv.outlined(&lp, rgb(0xD8_85_80), look.outline, 2.2, t);
            }

            // 蜷缩入睡时从右侧顺势轻盖上的暖奶杏毛毡小被子
            if tuck > 0.05 || cat_tucked {
                let w = if cat_tucked { 1.0 } else { tuck };
                let lift = 10.0 + 22.0 * w;
                let left_x = 122.0 - 64.0 * w;
                let mut pb = PathBuilder::new();
                pb.move_to(left_x, 146.0 - lift * 0.25);
                pb.cubic_to(
                    left_x + 22.0,
                    142.0 - lift,
                    152.0,
                    140.0 - lift * 0.85,
                    168.0,
                    140.0,
                );
                pb.cubic_to(146.0, 154.0, 74.0, 155.0, left_x, 146.0 - lift * 0.25);
                pb.close();
                if let Some(blanket) = pb.finish() {
                    cv.outlined(&blanket, rgb(0xFC_E8_D5), look.outline, 2.0, t);
                    // 温暖格纹细线
                    let mut stripe = PathBuilder::new();
                    stripe.move_to(left_x + 14.0, 144.0 - lift * 0.45);
                    stripe.quad_to((left_x + 162.0) * 0.5, 141.0 - lift * 0.65, 158.0, 142.0);
                    if let Some(sp) = stripe.finish() {
                        cv.stroke(&sp, rgba(0xD8_85_80, 140), 1.5, t);
                    }
                }
            }
            Some(())
        }
        PropLayer::Mid => Some(()),
    }
}

/// 瓦楞纸箱退出主题：`BehindCat` 画柔影、纸箱内壁与后盖，`InFrontOfCat` 画前箱壁、胶带爪印与开合箱盖。
pub(super) fn draw_depart_box(
    cv: &mut Canvas,
    rig: &RigPose,
    look: &Look,
    phase: PropPhase,
    body_t: Transform,
    layer: PropLayer,
) -> Option<()> {
    let t = pop_transform(body_t, (BOX_MID_X, BOX_B), phase, 12.0);
    let open = phase.param().clamp(0.0, 1.0);
    let cat_inside = rig.pelvis[0] > DOOR_CAT_HIDDEN_PELVIS_X;

    match layer {
        PropLayer::BehindCat => {
            if let Some(shadow) = canvas::oval(BOX_L - 6.0, BOX_B - 5.0, BOX_R + 6.0, BOX_B + 7.5) {
                cv.fill(&shadow, rgba(0x2A_20_1A, 48), t);
            }
            // 箱内深暖棕背壁（猫跳入时作为暗部衬托）
            let back = canvas::rounded_rect(BOX_L + 2.0, BOX_T - 8.0, BOX_R - 2.0, BOX_B, 3.0)?;
            cv.outlined(&back, rgb(0x9E_6E_3B), look.outline, 2.0, t);
            // 后方微敞开的纸箱内折边
            if open > 0.05 {
                let lift = 12.0 * open;
                let mut flap_b = PathBuilder::new();
                flap_b.move_to(BOX_L + 3.0, BOX_T - 6.0);
                flap_b.line_to(BOX_L + 9.0, BOX_T - 6.0 - lift);
                flap_b.line_to(BOX_R - 9.0, BOX_T - 6.0 - lift);
                flap_b.line_to(BOX_R - 3.0, BOX_T - 6.0);
                flap_b.close();
                if let Some(fb) = flap_b.finish() {
                    cv.outlined(&fb, rgb(0xB8_86_4D), look.outline, 1.8, t);
                }
            }
            Some(())
        }
        PropLayer::InFrontOfCat => {
            // 前箱壁（与开箱包裹同系暖牛皮纸配色）
            let front = canvas::rounded_rect(BOX_L, BOX_T, BOX_R, BOX_B, 3.5)?;
            cv.outlined(&front, rgb(0xD8_A8_6C), look.outline, 2.2, t);
            // 右侧窄阴影条，增添体积感
            if let Some(shade) =
                canvas::rounded_rect(BOX_R - 11.0, BOX_T + 1.5, BOX_R - 1.5, BOX_B - 1.5, 2.0)
            {
                cv.fill(&shade, rgba(0xB8_86_4D, 150), t);
            }
            // 封箱胶带条与小猫爪印章
            if let Some(tape) = canvas::rounded_rect(
                BOX_MID_X - 7.0,
                BOX_T + 1.5,
                BOX_MID_X + 7.0,
                BOX_T + 17.0,
                1.5,
            ) {
                cv.fill(&tape, rgba(0xF5_DF_B8, 210), t);
            }
            draw_box_paw_stamp(cv, (BOX_MID_X, BOX_T + 38.0), t);

            // 左右对称开合顶盖（open=0 合拢平盖，open=1 向外掀开）
            draw_box_flaps(cv, look, open, cat_inside, t);
            Some(())
        }
        PropLayer::Mid => Some(()),
    }
}

fn draw_box_flaps(cv: &mut Canvas, look: &Look, open: f32, cat_inside: bool, t: Transform) {
    let theta = open * std::f32::consts::PI * 0.72;
    let half_w = (BOX_R - BOX_L) * 0.5;
    let dx = half_w * theta.cos();
    let dy = half_w * theta.sin() * 0.68;
    let rim_depth = 6.5;

    // 左翻盖（铰链在 BOX_L，带透视厚度的梯形瓦楞盖板）
    let mut left_pb = PathBuilder::new();
    left_pb.move_to(BOX_L, BOX_T);
    left_pb.line_to(BOX_L + dx, BOX_T - dy);
    left_pb.line_to(BOX_L + dx + 3.0, BOX_T - dy - rim_depth);
    left_pb.line_to(BOX_L + 3.0, BOX_T - rim_depth);
    left_pb.close();
    if let Some(lp) = left_pb.finish() {
        cv.outlined(&lp, rgb(0xC4_92_57), look.outline, 1.9, t);
    }

    // 右翻盖（铰链在 BOX_R）
    let mut right_pb = PathBuilder::new();
    right_pb.move_to(BOX_R, BOX_T);
    right_pb.line_to(BOX_R - dx, BOX_T - dy);
    right_pb.line_to(BOX_R - dx - 3.0, BOX_T - dy - rim_depth);
    right_pb.line_to(BOX_R - 3.0, BOX_T - rim_depth);
    right_pb.close();
    if let Some(rp) = right_pb.finish() {
        cv.outlined(&rp, rgb(0xC4_92_57), look.outline, 1.9, t);
    }

    // 合盖后中缝处画一条轻快短缝线，提示箱子已扣好
    if cat_inside && open < 0.2 {
        let mut seam = PathBuilder::new();
        seam.move_to(BOX_MID_X, BOX_T - rim_depth);
        seam.line_to(BOX_MID_X, BOX_T + 1.0);
        if let Some(sp) = seam.finish() {
            cv.stroke(&sp, look.outline, 1.6, t);
        }
    }
}

fn draw_box_paw_stamp(cv: &mut Canvas, center: (f32, f32), t: Transform) {
    let (cx, cy) = center;
    let ink = rgba(0x8A_5A_2B, 145);
    if let Some(pad) = canvas::oval(cx - 5.5, cy - 2.0, cx + 5.5, cy + 5.0) {
        cv.fill(&pad, ink, t);
    }
    for (ox, oy) in [(-5.0, -5.2), (0.0, -6.8), (5.0, -5.2)] {
        if let Some(toe) = PathBuilder::from_circle(cx + ox, cy + oy, 2.0) {
            cv.fill(&toe, ink, t);
        }
    }
}
