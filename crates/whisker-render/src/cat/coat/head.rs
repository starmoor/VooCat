//! 品种头部额纹、面罩、斑块与老年猫眉吻银霜绘制。

use tiny_skia::{Color, Path, PathBuilder, Transform};

use crate::canvas::{self, Canvas};

use super::CoatPattern;
use crate::cat::{Look, rgba};

/// 裁在头轮廓内的品种额纹、面罩、斑块与老年银霜；`yaw` 为 1.0 时对应朝右稳态。
pub(in crate::cat) fn draw_breed_head_markings(
    cv: &mut Canvas,
    head_contour: &Path,
    head_t: Transform,
    yaw: f32,
    look: &Look,
    senior_silver: f32,
) {
    let face_dx = 5.0 * (yaw - 1.0);
    let muzzle = canvas::oval(113.0 + face_dx, 74.0, 155.0 + face_dx, 100.0);
    cv.clipped(head_contour, head_t, |layer| {
        match look.pattern {
            CoatPattern::Tabby => {
                if let Some(m) = &muzzle {
                    layer.fill(m, look.cream, Transform::identity());
                }
                draw_tabby_forehead_and_cheeks(layer, yaw, look.stripe, 3.8);
            }
            CoatPattern::ClassicTabby => {
                if let Some(m) = &muzzle {
                    layer.fill(m, look.cream, Transform::identity());
                }
                draw_tabby_forehead_and_cheeks(layer, yaw, look.stripe, 4.4);
                // 额头 M 字外侧弯眉纹
                let mx = face_dx * 0.4;
                let mut m_wing = PathBuilder::new();
                m_wing.move_to(111.0 + mx, 44.0);
                m_wing.quad_to(118.0 + mx, 40.0, 123.0 + mx, 46.5);
                m_wing.move_to(147.0 + mx, 44.0);
                m_wing.quad_to(140.0 + mx, 40.0, 135.0 + mx, 46.5);
                if let Some(mw) = m_wing.finish() {
                    layer.stroke(&mw, look.stripe, 2.8, Transform::identity());
                }
            }
            CoatPattern::Bicolor => {
                // 奶牛猫左右刘海额帽（中线留出雪白小倒 V 鼻梁）
                if let Some(left_cap) = canvas::oval(82.0, 24.0, 126.0 + face_dx * 0.4, 66.0) {
                    layer.fill(&left_cap, look.stripe, Transform::identity());
                }
                if let Some(right_cap) = canvas::oval(134.0 + face_dx * 0.4, 24.0, 178.0, 66.0) {
                    layer.fill(&right_cap, look.stripe, Transform::identity());
                }
            }
            CoatPattern::Calico => {
                // 三花猫：左侧暖橘额颊斑 + 右侧炭黑额顶斑
                if let Some(left_patch) = canvas::oval(82.0, 24.0, 128.0 + face_dx * 0.4, 70.0) {
                    layer.fill(&left_patch, look.stripe, Transform::identity());
                }
                if let Some(right_patch) = canvas::oval(132.0 + face_dx * 0.4, 24.0, 178.0, 66.0) {
                    layer.fill(&right_patch, look.patch, Transform::identity());
                }
                if let Some(m) = &muzzle {
                    layer.fill(m, look.cream, Transform::identity());
                }
            }
            CoatPattern::Solid => {
                if let Some(m) = &muzzle {
                    layer.fill(m, look.cream, Transform::identity());
                }
            }
            CoatPattern::Colorpoint => {
                // 布偶猫：双侧柔雾海豹棕颊面罩，中央保留招牌倒 V 白鼻梁与下巴
                let mask_col = crate::cat::with_alpha(look.stripe, 215);
                if let Some(left_mask) = canvas::oval(86.0, 32.0, 125.0 + face_dx * 0.4, 82.0) {
                    layer.fill(&left_mask, mask_col, Transform::identity());
                }
                if let Some(right_mask) = canvas::oval(137.0 + face_dx * 0.4, 32.0, 176.0, 82.0) {
                    layer.fill(&right_mask, mask_col, Transform::identity());
                }
                let mut blaze = PathBuilder::new();
                blaze.move_to(132.0 + face_dx * 0.5, 48.0);
                blaze.line_to(110.0 + face_dx, 98.0);
                blaze.line_to(156.0 + face_dx, 98.0);
                blaze.close();
                if let Some(bp) = blaze.finish() {
                    layer.fill(&bp, look.cream, Transform::identity());
                }
            }
            CoatPattern::Siamese => {
                // 暹罗猫：标志性深巧克力椭圆全脸面罩
                if let Some(mask) =
                    canvas::oval(96.0 + face_dx * 0.4, 44.0, 166.0 + face_dx * 0.4, 96.0)
                {
                    layer.fill(&mask, look.stripe, Transform::identity());
                }
            }
        }
        // 老年猫（9 岁以上）轻柔眉吻银霜
        if senior_silver > 0.01 {
            let frost_a = (senior_silver * 115.0).round().clamp(0.0, 125.0) as u8;
            let frost = rgba(0xF8_F5_F0, frost_a);
            if let Some(m) = canvas::oval(115.0 + face_dx, 75.5, 153.0 + face_dx, 97.5) {
                layer.fill(&m, frost, Transform::identity());
            }
            let brow_a = (senior_silver * 165.0).round().clamp(0.0, 175.0) as u8;
            let bx = face_dx * 0.4;
            let mut brows = PathBuilder::new();
            brows.move_to(108.0 + bx, 50.5);
            brows.quad_to(116.0 + bx, 47.5, 123.5 + bx, 50.0);
            brows.move_to(144.5 + bx, 50.0);
            brows.quad_to(152.0 + bx, 47.5, 160.0 + bx, 50.5);
            if let Some(bp) = brows.finish() {
                layer.stroke(&bp, rgba(0xFA_F7_F2, brow_a), 2.4, Transform::identity());
            }
        }
    });
}

fn draw_tabby_forehead_and_cheeks(layer: &mut Canvas, yaw: f32, color: Color, width: f32) {
    let mut hb = PathBuilder::new();
    for (x, len) in [(117.0, 12.0), (129.0, 14.5), (141.0, 12.0)] {
        hb.move_to(x - 0.8 * yaw, 33.5);
        hb.quad_to(x + 0.6 * yaw, 33.5 + len * 0.55, x - 0.4 * yaw, 33.5 + len);
    }
    for (x0, y0, x1, y1) in [
        (89.0, 62.0, 99.0, 64.0),
        (88.5, 70.0, 98.5, 71.0),
        (169.0, 62.0, 159.0, 64.0),
        (169.5, 70.0, 159.5, 71.0),
    ] {
        hb.move_to(x0, y0);
        hb.line_to(x1, y1);
    }
    if let Some(marks) = hb.finish() {
        layer.stroke(&marks, color, width, Transform::identity());
    }
}
