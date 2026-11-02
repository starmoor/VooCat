//! 品种毛色花纹绘制：为 8 种猫咪品种提供多类花纹与老年猫眉吻银霜细节。
//! 默认 `CoatPattern::Tabby` 保持与既有橘猫像素完全一致。

use tiny_skia::{Color, Path, PathBuilder, Transform};
use whisker_core::rig::RigPose;

use crate::canvas::{self, Canvas};

use super::{Look, rgba};

/// 品种毛色花纹模式（保持 `Copy`，随 `Look` 传递）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum CoatPattern {
    /// 经典条纹虎斑（橘猫、狸花猫）：额头三道短纹 + 两颊细纹 + 背部三道弧斑。
    #[default]
    Tabby,
    /// 美短经典大理石虎斑：粗朗 M 字额纹 + 侧腹旋涡环斑。
    ClassicTabby,
    /// 奶牛双色：雪白底色 + 墨黑耳帽/额冠与背部鞍斑。
    Bicolor,
    /// 三花斑块：瓷白底色 + 暖橘与炭黑非对称斑块。
    Calico,
    /// 纯色绒毛（英短蓝猫）：柔和绒面色块，无生硬虎斑条纹。
    Solid,
    /// 布偶重点色：奶油底色 + 柔雾海豹棕面罩（保留倒 V 白鼻梁）与耳尾重点色。
    Colorpoint,
    /// 暹罗重点色：烤奶象牙底色 + 深巧克力全脸椭圆面罩与耳尾重点色。
    Siamese,
}

/// 按品种花纹决定左右外耳底色（`ear_idx`: 0=左耳, 1=右耳）。
pub(super) fn ear_fill_color(look: &Look, ear_idx: usize) -> Color {
    match look.pattern {
        CoatPattern::Bicolor | CoatPattern::Colorpoint | CoatPattern::Siamese => look.stripe,
        CoatPattern::Calico => {
            if ear_idx == 0 {
                look.stripe
            } else {
                look.patch
            }
        }
        CoatPattern::Tabby | CoatPattern::ClassicTabby | CoatPattern::Solid => look.fur,
    }
}

/// 按品种花纹决定尾梢重点色。
pub(super) fn tail_tip_color(look: &Look) -> Color {
    match look.pattern {
        CoatPattern::Solid => look.far,
        _ => look.stripe,
    }
}

/// 裁在躯干轮廓内的品种毛色花纹（含浅色肚皮绒毛与背部斑纹）。
pub(super) fn draw_breed_torso_markings(
    cv: &mut Canvas,
    rig: &RigPose,
    torso: &Path,
    look: &Look,
    body_t: Transform,
) {
    let cx = (rig.pelvis[0] + rig.chest[0]) * 0.5 + 12.0 * rig.sit_blend;
    let cy = (rig.pelvis[1] + rig.torso_belly_drop) * 0.5;
    let belly = canvas::oval(
        cx - 26.0,
        cy - 16.0 - 8.0 * rig.sit_blend,
        cx + 32.0,
        rig.torso_belly_drop + 4.0,
    );
    cv.clipped(torso, body_t, |layer| {
        if let Some(belly) = &belly {
            layer.fill(belly, look.cream, Transform::identity());
        }
        draw_torso_pattern(layer, rig, look, Transform::identity(), 1.0);
    });
}

/// 在已裁剪的躯干图层内绘制品种背部斑纹，供稳态与 2.5D 转身路径共用。
pub(super) fn draw_torso_pattern(
    layer: &mut Canvas,
    rig: &RigPose,
    look: &Look,
    mark_t: Transform,
    alpha_scale: f32,
) {
    let scale_col = |c: Color| {
        if alpha_scale >= 0.999 {
            c
        } else {
            let a = (c.alpha() * 255.0 * alpha_scale.clamp(0.0, 1.0))
                .round()
                .clamp(0.0, 255.0) as u8;
            super::with_alpha(c, a)
        }
    };
    let stripe_col = scale_col(look.stripe);
    let patch_col = scale_col(look.patch);
    match look.pattern {
        CoatPattern::Tabby => {
            let start_x = rig.pelvis[0] - 2.0;
            for i in 0..3 {
                let x = start_x + i as f32 * 16.0;
                let y0 = rig.torso_back_arch - 3.0;
                let mut sb = PathBuilder::new();
                sb.move_to(x, y0);
                sb.quad_to(x + 3.5, y0 + 13.0, x - 2.0, y0 + 25.0);
                if let Some(stripe) = sb.finish() {
                    layer.stroke(&stripe, stripe_col, 6.0, mark_t);
                }
            }
        }
        CoatPattern::ClassicTabby => {
            let start_x = rig.pelvis[0] - 4.0;
            for i in 0..3 {
                let x = start_x + i as f32 * 15.0;
                let y0 = rig.torso_back_arch - 3.0;
                let mut sb = PathBuilder::new();
                sb.move_to(x, y0);
                sb.quad_to(x + 4.0, y0 + 11.0, x - 1.5, y0 + 21.0);
                if let Some(stripe) = sb.finish() {
                    layer.stroke(&stripe, stripe_col, 4.6, mark_t);
                }
            }
            // 美短经典侧腹靶心旋涡斑
            let sx = (rig.pelvis[0] + rig.chest[0]) * 0.5 - 3.0;
            let sy = (rig.torso_back_arch + rig.torso_belly_drop) * 0.5 - 2.0;
            if let Some(ring) = canvas::oval(sx - 13.0, sy - 9.0, sx + 13.0, sy + 9.0) {
                layer.stroke(&ring, stripe_col, 3.8, mark_t);
            }
            if let Some(core) = canvas::oval(sx - 5.5, sy - 4.0, sx + 5.5, sy + 4.0) {
                layer.fill(&core, stripe_col, mark_t);
            }
        }
        CoatPattern::Bicolor => {
            // 奶牛猫墨黑背部鞍斑 + 臀部圆斑；左缘外扩至躯干裁剪外并加大交叠，消除尾根处白三角缺口。
            let back_y = rig.torso_back_arch;
            if let Some(saddle) = canvas::oval(
                rig.pelvis[0] - 32.0,
                back_y - 10.0,
                rig.chest[0] + 6.0,
                back_y + 34.0,
            ) {
                layer.fill(&saddle, stripe_col, mark_t);
            }
            if let Some(hip_spot) = canvas::oval(
                rig.pelvis[0] - 32.0,
                rig.pelvis[1] - 14.0,
                rig.pelvis[0] + 8.0,
                rig.pelvis[1] + 22.0,
            ) {
                layer.fill(&hip_spot, stripe_col, mark_t);
            }
        }
        CoatPattern::Calico => {
            // 三花猫：背部暖橘大斑 + 后臀炭黑斑块
            let back_y = rig.torso_back_arch;
            if let Some(orange_patch) = canvas::oval(
                rig.pelvis[0] + 2.0,
                back_y - 10.0,
                rig.chest[0] + 14.0,
                back_y + 32.0,
            ) {
                layer.fill(&orange_patch, stripe_col, mark_t);
            }
            if let Some(dark_patch) = canvas::oval(
                rig.pelvis[0] - 24.0,
                back_y - 4.0,
                rig.pelvis[0] + 12.0,
                back_y + 34.0,
            ) {
                layer.fill(&dark_patch, patch_col, mark_t);
            }
        }
        CoatPattern::Solid => {
            // 英短纯色：仅在背脊加一层柔和的毛绒高光弧，突出圆润绒感
            let back_y = rig.torso_back_arch;
            if let Some(sheen) = canvas::oval(
                rig.pelvis[0] - 6.0,
                back_y - 4.0,
                rig.chest[0] + 8.0,
                back_y + 12.0,
            ) {
                layer.fill(&sheen, scale_col(rgba(0xFF_FF_FF, 28)), mark_t);
            }
        }
        CoatPattern::Colorpoint | CoatPattern::Siamese => {
            // 布偶/暹罗重点色：背脊与后腰带有柔雾烤奶渐变阴影
            let alpha = if look.pattern == CoatPattern::Siamese {
                78
            } else {
                54
            };
            let tint = scale_col(super::with_alpha(look.stripe, alpha));
            let back_y = rig.torso_back_arch;
            if let Some(mantle) = canvas::oval(
                rig.pelvis[0] - 16.0,
                back_y - 12.0,
                rig.chest[0] + 14.0,
                back_y + 26.0,
            ) {
                layer.fill(&mantle, tint, mark_t);
            }
        }
    }
}

/// 裁在头轮廓内的品种额纹、面罩、斑块与老年银霜；`yaw` 为 1.0 时对应朝右稳态。
pub(super) fn draw_breed_head_markings(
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
                let mask_col = super::with_alpha(look.stripe, 215);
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
