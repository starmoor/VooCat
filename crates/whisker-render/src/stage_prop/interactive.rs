//! 互动道具扩展包（饭碗 `FoodBowl`、水碗 `WaterBowl`、毛线球 `YarnBall`、猫抓板 `ScratchPost`）的分层手绘渲染。
//! 子模块导航：毛线球与猫抓板渲染见 `interactive/toys.rs`。

use tiny_skia::{Color, PathBuilder, Transform};
use whisker_core::stage_prop::{PropLayer, PropPhase};

use crate::{
    canvas::{self, Canvas},
    cat::{Look, rgb, rgba},
};

use super::pop_transform;

mod toys;
pub(super) use toys::{draw_scratch_post, draw_yarn_ball};

/// 陶瓷猫粮饭碗：`BehindCat` 画柔影、碗内壁与堆叠猫粮颗粒，`InFrontOfCat` 画前碗身与小鱼徽章。
pub(super) fn draw_food_bowl(
    cv: &mut Canvas,
    look: &Look,
    phase: PropPhase,
    body_t: Transform,
    layer: PropLayer,
) -> Option<()> {
    let t = pop_transform(body_t, (146.0, 152.0), phase, 10.0);
    let nibble = phase.param().clamp(0.0, 1.0);
    match layer {
        PropLayer::BehindCat => {
            draw_bowl_back(cv, look, rgb(0xE8_9A_80), rgb(0xF8_E4_D2), t)?;
            // 堆成小山的手绘猫粮颗粒，随啃食节律微幅跳动
            let jiggle = (nibble - 0.5) * 1.4;
            for (cx, cy, r, col) in [
                (136.0, 134.5 + jiggle * 0.4, 4.0, rgb(0xB6_72_3B)),
                (144.0, 132.5 - jiggle * 0.5, 4.4, rgb(0xCF_8B_4C)),
                (152.5, 134.0 + jiggle * 0.5, 4.2, rgb(0x9C_5D_2D)),
                (140.0, 136.8, 3.8, rgb(0xA66332)),
                (148.5, 136.6, 3.8, rgb(0xC2_7D_40)),
                (157.0, 136.5, 3.5, rgb(0xB6_72_3B)),
            ] {
                if let Some(k) = PathBuilder::from_circle(cx, cy, r) {
                    cv.outlined(&k, col, look.outline, 1.3, t);
                }
            }
            Some(())
        }
        PropLayer::InFrontOfCat => {
            draw_bowl_front(cv, look, rgb(0xE8_9A_80), rgb(0xF6_C4_AE), t);
            // 碗身中央小鱼剪影
            if let Some(fish) = canvas::oval(141.5, 143.5, 151.0, 148.5) {
                cv.fill(&fish, rgba(0xFF_F5_EB, 210), t);
            }
            let mut tail = PathBuilder::new();
            tail.move_to(141.8, 146.0);
            tail.line_to(138.0, 143.6);
            tail.line_to(138.0, 148.4);
            tail.close();
            if let Some(tp) = tail.finish() {
                cv.fill(&tp, rgba(0xFF_F5_EB, 210), t);
            }
            Some(())
        }
        PropLayer::Mid => Some(()),
    }
}

/// 陶瓷水碗：`BehindCat` 画柔影、碗内壁与动态水波纹，`InFrontOfCat` 画前碗身与釉面高光。
pub(super) fn draw_water_bowl(
    cv: &mut Canvas,
    look: &Look,
    phase: PropPhase,
    body_t: Transform,
    layer: PropLayer,
) -> Option<()> {
    let t = pop_transform(body_t, (146.0, 152.0), phase, 10.0);
    let ripple = phase.param().rem_euclid(1.0);
    match layer {
        PropLayer::BehindCat => {
            draw_bowl_back(cv, look, rgb(0x7E_B6_D9), rgb(0xD8_EE_F8), t)?;
            if let Some(pool) = canvas::oval(124.0, 131.5, 168.0, 141.5) {
                cv.fill(&pool, rgb(0x98_D8_F0), t);
            }
            // 同心浅水波纹随舔水相位向外轻柔扩散
            let rx = 4.0 + 13.0 * ripple;
            let ry = 1.4 + 3.2 * ripple;
            let alpha = ((1.0 - ripple) * 200.0).round().clamp(30.0, 200.0) as u8;
            if let Some(ring) = canvas::oval(146.0 - rx, 136.5 - ry, 146.0 + rx, 136.5 + ry) {
                cv.stroke(&ring, rgba(0xFF_FF_FF, alpha), 1.4, t);
            }
            if let Some(glint) = canvas::oval(131.0, 134.0, 139.0, 136.5) {
                cv.fill(&glint, rgba(0xFF_FF_FF, 150), t);
            }
            Some(())
        }
        PropLayer::InFrontOfCat => {
            draw_bowl_front(cv, look, rgb(0x7E_B6_D9), rgb(0xB4_DD_F2), t);
            // 碗身水滴小装饰
            let mut drop = PathBuilder::new();
            drop.move_to(146.0, 142.8);
            drop.cubic_to(149.2, 146.2, 148.5, 149.2, 146.0, 149.2);
            drop.cubic_to(143.5, 149.2, 142.8, 146.2, 146.0, 142.8);
            drop.close();
            if let Some(dp) = drop.finish() {
                cv.fill(&dp, rgba(0xFF_FF_FF, 200), t);
            }
            Some(())
        }
        PropLayer::Mid => Some(()),
    }
}

fn draw_bowl_back(
    cv: &mut Canvas,
    look: &Look,
    outer_col: Color,
    inner_col: Color,
    t: Transform,
) -> Option<()> {
    if let Some(shadow) = canvas::oval(116.0, 147.0, 176.0, 158.0) {
        cv.fill(&shadow, rgba(0x2A_20_1A, 46), t);
    }
    let rim = canvas::oval(119.0, 127.0, 173.0, 144.0)?;
    let inner = canvas::oval(123.5, 129.5, 168.5, 142.0)?;
    cv.outlined(&rim, outer_col, look.outline, 2.0, t);
    cv.fill(&inner, inner_col, t);
    Some(())
}

fn draw_bowl_front(cv: &mut Canvas, look: &Look, body_col: Color, hi_col: Color, t: Transform) {
    let mut pb = PathBuilder::new();
    pb.move_to(119.0, 136.0);
    pb.cubic_to(130.0, 144.5, 162.0, 144.5, 173.0, 136.0);
    pb.line_to(170.0, 149.5);
    pb.cubic_to(159.0, 156.0, 133.0, 156.0, 122.0, 149.5);
    pb.close();
    if let Some(front) = pb.finish() {
        cv.outlined(&front, body_col, look.outline, 2.0, t);
    }
    let mut hi = PathBuilder::new();
    hi.move_to(125.0, 143.0);
    hi.quad_to(132.0, 146.5, 137.5, 146.8);
    if let Some(hp) = hi.finish() {
        cv.stroke(&hp, hi_col, 2.0, t);
    }
}
