//! 互动道具扩展包（饭碗 `FoodBowl`、水碗 `WaterBowl`、毛线球 `YarnBall`、猫抓板 `ScratchPost`）的分层手绘渲染。

use tiny_skia::{Color, PathBuilder, Transform};
use whisker_core::stage_prop::{PropLayer, PropPhase};

use crate::{
    canvas::{self, Canvas},
    cat::{Look, rgb, rgba},
};

use super::pop_transform;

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

/// 手绕毛线球：`BehindCat` 画散落卷曲毛线尾与投影，`InFrontOfCat` 画随拨弄滚动的立体毛线球。
pub(super) fn draw_yarn_ball(
    cv: &mut Canvas,
    look: &Look,
    phase: PropPhase,
    body_t: Transform,
    layer: PropLayer,
) -> Option<()> {
    let roll = phase.param().clamp(0.0, 1.0);
    let cx = 138.0 + 18.0 * roll;
    let cy = 136.5;
    let r = 15.0;
    let t = pop_transform(body_t, (cx, 152.0), phase, 10.0);

    match layer {
        PropLayer::BehindCat => {
            if let Some(shadow) = canvas::oval(cx - 17.0, 147.0, cx + 17.0, 156.5) {
                cv.fill(&shadow, rgba(0x2A_20_1A, 46), t);
            }
            // 从球底拖出的松软毛线头（随滚动轻轻起伏）
            let wave = (roll - 0.5) * 6.0;
            let mut tail = PathBuilder::new();
            tail.move_to(cx - 10.0, cy + 12.0);
            tail.cubic_to(
                cx - 24.0,
                154.0 + wave,
                cx - 32.0,
                142.0 - wave,
                cx - 44.0,
                150.0,
            );
            if let Some(tp) = tail.finish() {
                cv.stroke(&tp, look.outline, 4.2, t);
                cv.stroke(&tp, rgb(0xE8_7A_82), 2.2, t);
            }
            Some(())
        }
        PropLayer::InFrontOfCat => {
            let ball = PathBuilder::from_circle(cx, cy, r)?;
            cv.outlined(&ball, rgb(0xE8_7A_82), look.outline, 2.2, t);
            // 球体内部交错缠绕的毛线纹路，随滚动角旋转
            let rot = Transform::from_translate(-cx, -cy)
                .post_rotate(roll * 135.0)
                .post_translate(cx, cy);
            cv.clipped(&ball, t, |layer| {
                // 柔和受光与阴影渐变块
                if let Some(hi) = PathBuilder::from_circle(cx - 4.5, cy - 4.5, 9.0) {
                    layer.fill(&hi, rgba(0xFA_BA_BE, 130), Transform::identity());
                }
                if let Some(sh) = PathBuilder::from_circle(cx + 6.5, cy + 6.5, 10.5) {
                    layer.fill(&sh, rgba(0xB8_4D_56, 95), Transform::identity());
                }
                let mut strands = PathBuilder::new();
                for dy in [-7.0, -1.5, 4.0, 9.5] {
                    strands.move_to(cx - 16.0, cy + dy);
                    strands.quad_to(cx, cy + dy - 5.0, cx + 16.0, cy + dy + 1.5);
                }
                for dx in [-6.5, 0.5, 7.5] {
                    strands.move_to(cx + dx, cy - 16.0);
                    strands.quad_to(cx + dx + 5.0, cy, cx + dx - 2.0, cy + 16.0);
                }
                if let Some(st) = strands.finish() {
                    layer.stroke(&st, rgba(0x8C_32_3B, 145), 1.5, rot);
                }
            });
            Some(())
        }
        PropLayer::Mid => Some(()),
    }
}

/// 剑麻猫抓板立柱：`BehindCat` 画木底座、剑麻绳柱与毛绒顶帽，`InFrontOfCat` 画挠抓动势线与麻屑。
pub(super) fn draw_scratch_post(
    cv: &mut Canvas,
    look: &Look,
    phase: PropPhase,
    body_t: Transform,
    layer: PropLayer,
) -> Option<()> {
    let t = pop_transform(body_t, (154.0, 152.0), phase, 12.0);
    let rake = phase.param().clamp(0.0, 1.0);
    match layer {
        PropLayer::BehindCat => {
            if let Some(shadow) = canvas::oval(122.0, 147.0, 182.0, 158.0) {
                cv.fill(&shadow, rgba(0x2A_20_1A, 48), t);
            }
            // 厚实暖木底座
            let base_front = canvas::rounded_rect(126.0, 143.0, 178.0, 153.5, 3.0)?;
            cv.outlined(&base_front, rgb(0xB9_8A_58), look.outline, 2.0, t);
            if let Some(base_top) = canvas::rounded_rect(126.0, 139.0, 178.0, 146.5, 3.0) {
                cv.outlined(&base_top, rgb(0xE2_BC_8B), look.outline, 1.9, t);
            }
            // 剑麻缠绳立柱
            let post = canvas::rounded_rect(144.0, 56.0, 168.0, 142.0, 3.0)?;
            cv.outlined(&post, rgb(0xD9_B6_84), look.outline, 2.2, t);
            cv.clipped(&post, t, |layer| {
                if let Some(shade) = canvas::rounded_rect(161.0, 56.0, 168.0, 142.0, 0.0) {
                    layer.fill(&shade, rgba(0xA6_7C_4A, 110), Transform::identity());
                }
                let mut rope = PathBuilder::new();
                let mut y = 62.0;
                while y < 140.0 {
                    rope.move_to(143.0, y);
                    rope.line_to(169.0, y + 3.2);
                    y += 5.5;
                }
                if let Some(rp) = rope.finish() {
                    layer.stroke(&rp, rgba(0x9C_72_42, 165), 1.3, Transform::identity());
                }
            });
            // 毛绒软顶帽 + 垂挂小毛球
            let cap = canvas::rounded_rect(139.0, 46.0, 173.0, 58.0, 5.0)?;
            cv.outlined(&cap, rgb(0xF1_B4_AE), look.outline, 2.0, t);
            let mut string = PathBuilder::new();
            string.move_to(171.0, 56.0);
            string.quad_to(176.0, 66.0, 174.0 + (rake - 0.5) * 3.0, 75.0);
            if let Some(sp) = string.finish() {
                cv.stroke(&sp, look.outline, 1.4, t);
            }
            if let Some(pom) = PathBuilder::from_circle(174.0 + (rake - 0.5) * 3.0, 78.0, 4.5) {
                cv.outlined(&pom, rgb(0xFC_E8_D5), look.outline, 1.5, t);
            }
            Some(())
        }
        PropLayer::InFrontOfCat => {
            // 轻快抓挠动势短线与两粒剑麻碎屑
            let dy = (rake - 0.5) * 6.0;
            let mut streaks = PathBuilder::new();
            for (ox, oy) in [(145.5, 104.0 + dy), (148.0, 111.0 - dy * 0.7)] {
                streaks.move_to(ox, oy);
                streaks.line_to(ox + 4.0, oy + 6.5);
            }
            if let Some(st) = streaks.finish() {
                cv.stroke(&st, rgba(0xFF_F4_E0, 210), 1.8, t);
            }
            for (fx, fy) in [(134.0, 118.0 + dy), (138.0, 126.0 - dy)] {
                if let Some(fleck) = PathBuilder::from_circle(fx, fy, 1.6) {
                    cv.fill(&fleck, rgba(0xD9_B6_84, 215), t);
                }
            }
            Some(())
        }
        PropLayer::Mid => Some(()),
    }
}
