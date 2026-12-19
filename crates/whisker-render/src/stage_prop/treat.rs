//! 零食投喂舞台道具（小鱼干 `TreatFish`、猫条 `TreatTube`）的双层手绘渲染。

use std::f32::consts::{PI, TAU};

use tiny_skia::{PathBuilder, Transform};
use whisker_core::stage_prop::{PropLayer, PropPhase};

use crate::{
    canvas::{self, Canvas},
    cat::{Look, rgb, rgba},
};

use super::pop_transform;

/// 小鱼干投喂：`BehindCat` 画接地柔影与奶油小食碟后沿，`InFrontOfCat` 画小食碟前沿、金黄酥脆小鱼干与满足微光。
pub(super) fn draw_treat_fish(
    cv: &mut Canvas,
    look: &Look,
    phase: PropPhase,
    body_t: Transform,
    layer: PropLayer,
) -> Option<()> {
    let t = pop_transform(body_t, (146.0, 150.0), phase, 8.0);
    let cyc = phase.param().clamp(0.0, 1.0);
    // 0..0.28 轻快落向小碟，0.28..1.0 在碟面微晃等待啃咬
    let drop_y = if cyc < 0.28 {
        let left = 1.0 - cyc / 0.28;
        -24.0 * left * left
    } else {
        ((cyc - 0.28) * TAU * 2.0).sin() * 1.4
    };
    let wobble_deg = ((cyc * TAU * 1.5).sin()) * 5.0;

    match layer {
        PropLayer::BehindCat => {
            if let Some(shadow) = canvas::oval(114.0, 146.0, 178.0, 158.0) {
                cv.fill(&shadow, rgba(0x2A_20_18, 46), t);
            }
            // 奶油陶瓷小食碟底盘
            let plate = canvas::oval(118.0, 136.0, 174.0, 154.5)?;
            cv.outlined(&plate, rgb(0xF8_F2_E6), look.outline, 2.0, t);
            if let Some(well) = canvas::oval(126.0, 140.0, 166.0, 150.0) {
                cv.fill(&well, rgb(0xEA_DF_CC), t);
            }
            Some(())
        }
        PropLayer::InFrontOfCat => {
            // 小食碟前沿微弧高光（柔和托住小鱼干）
            let mut rim = PathBuilder::new();
            rim.move_to(122.0, 148.5);
            rim.quad_to(146.0, 156.5, 170.0, 148.5);
            if let Some(r) = rim.finish() {
                cv.stroke(&r, look.outline, 2.0, t);
            }

            // 金黄烤色小鱼干（鱼头朝向猫嘴，尾巴俏皮微翘）
            let fx = 146.0;
            let fy = 136.0 + drop_y;
            let fish_t = Transform::from_translate(-fx, -fy)
                .post_rotate(-14.0 + wobble_deg)
                .post_translate(fx, fy)
                .post_concat(t);
            draw_dried_fish_body(cv, look, (fx, fy), fish_t);

            // 两枚克制暖金满足微星点
            let glow = 0.55 + 0.45 * (cyc * PI * 2.0).sin().abs();
            for (sx, sy, sr) in [(164.0, 114.0, 4.0), (132.0, 118.0, 3.0)] {
                if let Some(star) = small_star(sx, sy, sr, sr * 0.34) {
                    cv.fill(&star, rgba(0xFF_D8_6B, (210.0 * glow) as u8), t);
                }
            }
            Some(())
        }
        PropLayer::Mid => Some(()),
    }
}

fn draw_dried_fish_body(cv: &mut Canvas, look: &Look, center: (f32, f32), t: Transform) {
    let (cx, cy) = center;
    // 剪刀尾鳍（位于右侧）
    let mut tail = PathBuilder::new();
    tail.move_to(cx + 12.0, cy);
    tail.line_to(cx + 21.5, cy - 7.5);
    tail.quad_to(cx + 18.0, cy, cx + 21.5, cy + 7.5);
    tail.close();

    // 饱满小鱼干躯干（略带烘焙暖金渐变感）
    if let Some(tail_p) = tail.finish()
        && let Some(body) = canvas::oval(cx - 17.5, cy - 8.2, cx + 14.5, cy + 8.2)
    {
        cv.outlined_union(&[&tail_p, &body], rgb(0xE8_AE_52), look.outline, 2.0, t);
    }

    // 浅奶金鱼腹高光
    if let Some(belly) = canvas::oval(cx - 12.0, cy + 0.5, cx + 9.0, cy + 6.2) {
        cv.fill(&belly, rgb(0xFA_DC_9C), t);
    }

    // 烘焙焦糖背纹（3 道小弧线）
    let mut stripes = PathBuilder::new();
    for ox in [-3.0f32, 2.5, 7.5] {
        stripes.move_to(cx + ox, cy - 6.8);
        stripes.quad_to(cx + ox - 1.5, cy - 1.8, cx + ox + 0.5, cy + 1.5);
    }
    if let Some(st) = stripes.finish() {
        cv.stroke(&st, rgba(0x9E_62_22, 165), 1.4, t);
    }

    // 可爱小鱼眼与鳃弧
    if let Some(eye) = PathBuilder::from_circle(cx - 10.5, cy - 1.5, 1.8) {
        cv.fill(&eye, look.outline, t);
    }
    let mut gill = PathBuilder::new();
    gill.move_to(cx - 6.2, cy - 4.2);
    gill.quad_to(cx - 4.2, cy, cx - 6.2, cy + 4.2);
    if let Some(g) = gill.finish() {
        cv.stroke(&g, rgba(0x8A_52_1B, 175), 1.3, t);
    }
}

/// 猫条投喂：`BehindCat` 留一层柔光衬托，`InFrontOfCat` 从右侧优雅递出马卡龙粉猫条与挤出的奶黄肉泥。
pub(super) fn draw_treat_tube(
    cv: &mut Canvas,
    look: &Look,
    phase: PropPhase,
    body_t: Transform,
    layer: PropLayer,
) -> Option<()> {
    let t = pop_transform(body_t, (156.0, 96.0), phase, 6.0);
    let cyc = phase.param().clamp(0.0, 1.0);
    let nudge = (cyc * TAU).sin() * 2.2;

    match layer {
        PropLayer::BehindCat => {
            if let Some(glow) = canvas::oval(128.0, 74.0, 178.0, 118.0) {
                cv.fill(&glow, rgba(0xFF_E6_B0, 38), t);
            }
            Some(())
        }
        PropLayer::InFrontOfCat => {
            // 猫条主体绕口端倾斜递向猫嘴边（全部收束在 x <= 180 零裁切）
            let tip_x = 136.0 - nudge * 0.6;
            let tip_y = 92.0 + nudge * 0.3;
            let tube_t = Transform::from_translate(-tip_x, -tip_y)
                .post_rotate(-18.0 + nudge * 1.2)
                .post_translate(tip_x, tip_y)
                .post_concat(t);

            // 1. 管口挤出的温润奶黄肉泥小水滴
            let squeeze = 0.78 + 0.22 * (cyc * TAU * 1.5).sin().abs();
            let mut puree = PathBuilder::new();
            puree.move_to(tip_x + 2.0, tip_y - 4.5);
            puree.cubic_to(
                tip_x - 8.5 * squeeze,
                tip_y - 5.5,
                tip_x - 9.5 * squeeze,
                tip_y + 5.5,
                tip_x + 2.0,
                tip_y + 4.5,
            );
            puree.close();
            if let Some(pp) = puree.finish() {
                cv.outlined(&pp, rgb(0xF6_CE_7A), look.outline, 1.8, tube_t);
            }
            if let Some(hi) = canvas::oval(tip_x - 5.2, tip_y - 2.4, tip_x - 1.2, tip_y - 0.2) {
                cv.fill(&hi, rgba(0xFF_F8_E4, 210), tube_t);
            }

            // 2. 马卡龙珊瑚粉猫条包装管（含奶油白条纹与撕口锯齿）
            let tube =
                canvas::rounded_rect(tip_x + 1.0, tip_y - 8.5, tip_x + 44.0, tip_y + 8.5, 3.5)?;
            cv.outlined(&tube, rgb(0xF6_8E_86), look.outline, 2.0, tube_t);
            if let Some(band) =
                canvas::rounded_rect(tip_x + 11.0, tip_y - 6.8, tip_x + 31.0, tip_y + 6.8, 2.0)
            {
                cv.fill(&band, rgb(0xFF_F3_E4), tube_t);
            }
            // 包装中央可爱小鱼图标
            if let Some(mini_fish) =
                canvas::oval(tip_x + 16.5, tip_y - 3.2, tip_x + 25.5, tip_y + 3.2)
            {
                cv.fill(&mini_fish, rgb(0xE8_82_72), tube_t);
            }
            // 尾端压封压纹
            let mut crimp = PathBuilder::new();
            for ox in [37.0f32, 40.5] {
                crimp.move_to(tip_x + ox, tip_y - 6.8);
                crimp.line_to(tip_x + ox, tip_y + 6.8);
            }
            if let Some(cr) = crimp.finish() {
                cv.stroke(&cr, rgba(0xA6_4D_46, 155), 1.3, tube_t);
            }
            Some(())
        }
        PropLayer::Mid => Some(()),
    }
}

fn small_star(cx: f32, cy: f32, outer: f32, inner: f32) -> Option<tiny_skia::Path> {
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
