//! 平安夜迷你圣诞树场景叠层：三层叠翠树冠、暖木底座、树顶奶油金五角星、呼吸闪烁彩灯与系丝带小礼物盒。

use std::f32::consts::{PI, TAU};

use tiny_skia::{Color, Path, PathBuilder, Transform};

use crate::canvas::{self, Canvas};

/// 迷你圣诞树在 `192×192` 猫画布内的安全侧方桌面锚点（避开猫脸、气泡区、右下胶囊与水碗）。
const TREE_CX: f32 = 34.0;
const TREE_BASE_Y: f32 = 160.0;

/// 整窗场景内叠加的平安夜迷你圣诞树渲染参数（默认关闭，仅圣诞彩蛋开启时传 `Some`）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChristmasTreeOverlay {
    /// 彩灯与星芒呼吸闪烁相位 `0.0..=1.0`。
    pub twinkle_phase: f32,
    /// 整体可见度与暖光强度 `0.0..=1.0`（`<= 0.005` 时跳过绘制）。
    pub intensity: f32,
}

impl ChristmasTreeOverlay {
    /// 构造默认满强度的迷你圣诞树叠层参数。
    pub const fn new(twinkle_phase: f32) -> Self {
        Self {
            twinkle_phase,
            intensity: 1.0,
        }
    }

    /// 设置整体可见度与暖光强度（`0.0..=1.0`）。
    pub const fn with_intensity(mut self, intensity: f32) -> Self {
        self.intensity = intensity;
        self
    }
}

/// 在 `cv` 上按 `origin`（通常为 `(0.0, CAT_TOP)`）绘制迷你圣诞树与树底小礼物盒。
/// 参数包含非有限值（NaN/Infinity）或强度不大于 `0.005` 时跳过绘制并返回 `false`。
pub fn draw_christmas_tree(
    cv: &mut Canvas,
    overlay: ChristmasTreeOverlay,
    origin: (f32, f32),
) -> bool {
    if !overlay.twinkle_phase.is_finite()
        || !overlay.intensity.is_finite()
        || !origin.0.is_finite()
        || !origin.1.is_finite()
    {
        return false;
    }
    let alpha = overlay.intensity.clamp(0.0, 1.0);
    if alpha <= 0.005 {
        return false;
    }
    let phase = overlay.twinkle_phase.rem_euclid(1.0);
    let t = Transform::from_translate(origin.0, origin.1);

    draw_ground_shadow(cv, alpha, t);
    draw_wood_base_and_trunk(cv, alpha, t);
    draw_foliage_tiers(cv, alpha, t);
    draw_topper_star(cv, phase, alpha, t);
    draw_twinkling_lights(cv, phase, alpha, t);
    draw_gift_box(cv, alpha, t);
    true
}

fn rgba(hex: u32, alpha: f32) -> Color {
    let r = ((hex >> 16) & 0xFF) as u8;
    let g = ((hex >> 8) & 0xFF) as u8;
    let b = (hex & 0xFF) as u8;
    let a = (alpha.clamp(0.0, 1.0) * 255.0).round() as u8;
    Color::from_rgba8(r, g, b, a)
}

fn draw_ground_shadow(cv: &mut Canvas, alpha: f32, t: Transform) {
    if let Some(outer) = canvas::oval(
        TREE_CX - 20.0,
        TREE_BASE_Y + 3.0,
        TREE_CX + 23.0,
        TREE_BASE_Y + 11.0,
    ) {
        cv.fill(&outer, rgba(0x3A_2F_28, 0.14 * alpha), t);
    }
    if let Some(inner) = canvas::oval(
        TREE_CX - 14.0,
        TREE_BASE_Y + 4.0,
        TREE_CX + 18.0,
        TREE_BASE_Y + 9.4,
    ) {
        cv.fill(&inner, rgba(0x2F_24_1E, 0.14 * alpha), t);
    }
}

fn draw_wood_base_and_trunk(cv: &mut Canvas, alpha: f32, t: Transform) {
    let outline = rgba(0x52_34_22, 0.94 * alpha);

    // 暖木树干
    if let Some(trunk) = canvas::rounded_rect(
        TREE_CX - 3.6,
        TREE_BASE_Y - 12.0,
        TREE_CX + 3.6,
        TREE_BASE_Y - 1.5,
        1.5,
    ) {
        cv.outlined(&trunk, rgba(0x88_55_35, 0.98 * alpha), outline, 1.35, t);
    }

    // 暖木圆盆底座
    let mut tub = PathBuilder::new();
    tub.move_to(TREE_CX - 10.5, TREE_BASE_Y - 3.0);
    tub.line_to(TREE_CX - 8.2, TREE_BASE_Y + 6.4);
    tub.quad_to(TREE_CX, TREE_BASE_Y + 8.6, TREE_CX + 8.2, TREE_BASE_Y + 6.4);
    tub.line_to(TREE_CX + 10.5, TREE_BASE_Y - 3.0);
    tub.close();
    if let Some(tub_path) = tub.finish() {
        cv.outlined(&tub_path, rgba(0xA6_6A_43, 0.98 * alpha), outline, 1.45, t);
        cv.clipped(&tub_path, t, |layer| {
            if let Some(shade) = canvas::oval(
                TREE_CX + 1.5,
                TREE_BASE_Y - 3.0,
                TREE_CX + 13.0,
                TREE_BASE_Y + 9.0,
            ) {
                layer.fill(
                    &shade,
                    rgba(0x84_4F_2E, 0.48 * alpha),
                    Transform::identity(),
                );
            }
            // 木桶红金细腰带
            let mut band = PathBuilder::new();
            band.move_to(TREE_CX - 11.0, TREE_BASE_Y + 1.4);
            band.quad_to(
                TREE_CX,
                TREE_BASE_Y + 3.2,
                TREE_CX + 11.0,
                TREE_BASE_Y + 1.4,
            );
            if let Some(band_path) = band.finish() {
                layer.stroke(
                    &band_path,
                    rgba(0xC8_38_38, 0.85 * alpha),
                    1.8,
                    Transform::identity(),
                );
            }
        });
    }
    // 底座上沿圆润木圈
    if let Some(rim) = canvas::rounded_rect(
        TREE_CX - 11.5,
        TREE_BASE_Y - 5.2,
        TREE_CX + 11.5,
        TREE_BASE_Y - 1.8,
        1.6,
    ) {
        cv.outlined(&rim, rgba(0xBC_7D_52, 0.98 * alpha), outline, 1.35, t);
    }
}

fn draw_foliage_tiers(cv: &mut Canvas, alpha: f32, t: Transform) {
    let outline = rgba(0x23_4B_34, 0.94 * alpha);
    // 三层叠翠树冠（自下而上绘制，上层轻压下层）
    let tiers: [(f32, f32, f32, u32, u32); 3] = [
        (TREE_BASE_Y - 10.0, 21.0, 22.0, 0x2F_6E_49, 0x25_59_3A),
        (TREE_BASE_Y - 24.5, 16.5, 20.0, 0x3C_84_57, 0x2F_6D_46),
        (TREE_BASE_Y - 38.5, 11.5, 18.0, 0x4E_9B_68, 0x3D_81_54),
    ];
    for (base_y, half_w, height, fill_hex, shade_hex) in tiers {
        if let Some(tier) = pine_tier_path(TREE_CX, base_y, half_w, height) {
            cv.outlined(&tier, rgba(fill_hex, 0.99 * alpha), outline, 1.5, t);
            cv.clipped(&tier, t, |layer| {
                // 右侧柔暗面增加立体感
                let mut shade = PathBuilder::new();
                shade.move_to(TREE_CX + 1.0, base_y - height);
                shade.line_to(TREE_CX + half_w + 2.0, base_y + 2.0);
                shade.line_to(TREE_CX + 2.0, base_y + 2.0);
                shade.close();
                if let Some(shade_path) = shade.finish() {
                    layer.fill(
                        &shade_path,
                        rgba(shade_hex, 0.45 * alpha),
                        Transform::identity(),
                    );
                }
                // 树梢轻霜高光
                let mut frost = PathBuilder::new();
                frost.move_to(TREE_CX - half_w * 0.72, base_y - height * 0.16);
                frost.quad_to(
                    TREE_CX - half_w * 0.36,
                    base_y - height * 0.52,
                    TREE_CX - 1.5,
                    base_y - height + 2.5,
                );
                if let Some(frost_path) = frost.finish() {
                    layer.stroke(
                        &frost_path,
                        rgba(0xEC_F8_F1, 0.38 * alpha),
                        1.6,
                        Transform::identity(),
                    );
                }
            });
        }
    }
}

fn pine_tier_path(cx: f32, base_y: f32, half_w: f32, height: f32) -> Option<Path> {
    let tip_y = base_y - height;
    let mut pb = PathBuilder::new();
    pb.move_to(cx, tip_y);
    pb.quad_to(
        cx + half_w * 0.56,
        tip_y + height * 0.58,
        cx + half_w,
        base_y,
    );
    // 底部柔和波浪松枝收边
    pb.quad_to(cx + half_w * 0.5, base_y + 3.0, cx, base_y + 1.4);
    pb.quad_to(cx - half_w * 0.5, base_y + 3.0, cx - half_w, base_y);
    pb.quad_to(cx - half_w * 0.56, tip_y + height * 0.58, cx, tip_y);
    pb.close();
    pb.finish()
}

fn draw_topper_star(cv: &mut Canvas, phase: f32, alpha: f32, t: Transform) {
    let sx = TREE_CX;
    let sy = TREE_BASE_Y - 58.5;
    let pulse = 0.5 + 0.5 * (phase * TAU).sin();

    // 柔和奶油金星芒外晕
    if let Some(halo) = PathBuilder::from_circle(sx, sy, 7.6 + 1.4 * pulse) {
        cv.fill(&halo, rgba(0xFF_E7_94, (0.24 + 0.18 * pulse) * alpha), t);
    }
    if let Some(star) = star_path(sx, sy, 6.2, 2.9) {
        cv.outlined(
            &star,
            rgba(0xFF_DF_74, 0.99 * alpha),
            rgba(0xA6_72_24, 0.92 * alpha),
            1.25,
            t,
        );
    }
    if let Some(glint) = PathBuilder::from_circle(sx - 0.8, sy - 0.8, 1.4) {
        cv.fill(&glint, rgba(0xFF_FB_E4, 0.92 * alpha), t);
    }
}

fn star_path(cx: f32, cy: f32, outer_r: f32, inner_r: f32) -> Option<Path> {
    let mut pb = PathBuilder::new();
    for i in 0..10 {
        let angle = -PI * 0.5 + (i as f32) * (PI / 5.0);
        let r = if i % 2 == 0 { outer_r } else { inner_r };
        let x = cx + angle.cos() * r;
        let y = cy + angle.sin() * r;
        if i == 0 {
            pb.move_to(x, y);
        } else {
            pb.line_to(x, y);
        }
    }
    pb.close();
    pb.finish()
}

fn draw_twinkling_lights(cv: &mut Canvas, phase: f32, alpha: f32, t: Transform) {
    // 红 / 奶油金 / 暖白 错落呼吸闪烁彩灯
    let bulbs: [(f32, f32, u32, f32); 7] = [
        (TREE_CX - 3.6, TREE_BASE_Y - 43.0, 0xEB_4B_4B, 0.00),
        (TREE_CX + 4.4, TREE_BASE_Y - 39.5, 0xFF_D8_6B, 0.22),
        (TREE_CX - 8.2, TREE_BASE_Y - 29.0, 0xFF_FA_E4, 0.41),
        (TREE_CX + 1.0, TREE_BASE_Y - 26.5, 0xEB_4B_4B, 0.63),
        (TREE_CX + 9.2, TREE_BASE_Y - 25.0, 0xFF_D8_6B, 0.84),
        (TREE_CX - 11.4, TREE_BASE_Y - 14.0, 0xFF_D8_6B, 0.15),
        (TREE_CX + 6.8, TREE_BASE_Y - 13.0, 0xFF_FA_E4, 0.52),
    ];
    for (bx, by, hex, offset) in bulbs {
        let glow = 0.45 + 0.55 * ((phase + offset) * TAU).sin().abs();
        if let Some(halo) = PathBuilder::from_circle(bx, by, 3.6 + 0.9 * glow) {
            cv.fill(&halo, rgba(hex, 0.30 * glow * alpha), t);
        }
        if let Some(bulb) = PathBuilder::from_circle(bx, by, 2.05) {
            cv.fill(&bulb, rgba(hex, (0.72 + 0.28 * glow) * alpha), t);
        }
        if let Some(hi) = PathBuilder::from_circle(bx - 0.55, by - 0.55, 0.65) {
            cv.fill(&hi, rgba(0xFF_FF_FF, 0.85 * glow * alpha), t);
        }
    }
}

fn draw_gift_box(cv: &mut Canvas, alpha: f32, t: Transform) {
    let gx = TREE_CX + 13.0;
    let gy = TREE_BASE_Y + 2.5;
    let outline = rgba(0x5E_2B_24, 0.92 * alpha);
    let box_fill = rgba(0xD9_4E_4A, 0.98 * alpha);
    let ribbon = rgba(0xF7_D4_7A, 0.98 * alpha);

    // 小礼物盒主体
    if let Some(body) = canvas::rounded_rect(gx - 6.0, gy - 4.2, gx + 6.0, gy + 4.8, 1.5) {
        cv.outlined(&body, box_fill, outline, 1.25, t);
    }
    // 盒盖
    if let Some(lid) = canvas::rounded_rect(gx - 6.6, gy - 6.2, gx + 6.6, gy - 3.4, 1.2) {
        cv.outlined(&lid, rgba(0xE6_5F_5A, 0.98 * alpha), outline, 1.15, t);
    }
    // 十字奶油金丝带
    if let Some(v_ribbon) = canvas::rounded_rect(gx - 1.3, gy - 6.0, gx + 1.3, gy + 4.6, 0.5) {
        cv.fill(&v_ribbon, ribbon, t);
    }
    if let Some(h_ribbon) = canvas::rounded_rect(gx - 5.8, gy - 0.8, gx + 5.8, gy + 1.4, 0.4) {
        cv.fill(&h_ribbon, ribbon, t);
    }
    // 盒顶迷你蝴蝶结
    for dir in [-1.0f32, 1.0] {
        if let Some(loop_path) = canvas::oval(
            gx + dir * 2.2 - 2.2,
            gy - 8.4,
            gx + dir * 2.2 + 2.2,
            gy - 5.6,
        ) {
            cv.outlined(&loop_path, ribbon, outline, 0.95, t);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::{self, SceneOverlays, SceneStyle, ShadowStyle};
    use whisker_core::{pose::Pose, rig::RigPose};

    fn count_opaque(rgba: &[u8]) -> usize {
        rgba.chunks_exact(4).filter(|px| px[3] > 0).count()
    }

    fn assert_premul_safe(rgba: &[u8]) {
        for (i, px) in rgba.chunks_exact(4).enumerate() {
            assert!(
                px[0] <= px[3] && px[1] <= px[3] && px[2] <= px[3],
                "预乘 Alpha 越界 at pixel {i}: {px:?}"
            );
        }
    }

    #[test]
    fn guards_non_finite_and_zero_intensity_with_zero_pixels() {
        for bad in [
            ChristmasTreeOverlay::new(f32::NAN),
            ChristmasTreeOverlay::new(f32::INFINITY),
            ChristmasTreeOverlay::new(0.25).with_intensity(f32::NAN),
            ChristmasTreeOverlay::new(0.25).with_intensity(f32::NEG_INFINITY),
            ChristmasTreeOverlay::new(0.25).with_intensity(0.0),
        ] {
            let mut cv = Canvas::new(192, 192, 1.0).unwrap();
            assert!(!draw_christmas_tree(&mut cv, bad, (0.0, 0.0)));
            assert_eq!(count_opaque(&cv.into_frame().rgba), 0);
        }
        let mut cv = Canvas::new(192, 192, 1.0).unwrap();
        assert!(!draw_christmas_tree(
            &mut cv,
            ChristmasTreeOverlay::new(0.2),
            (f32::NAN, 0.0)
        ));
        assert_eq!(count_opaque(&cv.into_frame().rgba), 0);
    }

    #[test]
    fn renders_unclipped_twinkling_tree_and_zero_diff_when_none() {
        let mut cv_a = Canvas::new(192, 192, 1.0).unwrap();
        assert!(draw_christmas_tree(
            &mut cv_a,
            ChristmasTreeOverlay::new(0.0),
            (0.0, 0.0)
        ));
        let frame_a = cv_a.into_frame();
        assert_premul_safe(&frame_a.rgba);
        let diag = frame_a.diagnostics();
        assert!(diag.opaque_pixels > 900, "圣诞树可见像素过少");
        assert!(!diag.is_clipped, "圣诞树不得触边裁切");
        for (x, y) in [(0, 0), (191, 0), (0, 191), (191, 191)] {
            let idx = (y * 192 + x) * 4;
            assert_eq!(frame_a.rgba[idx + 3], 0);
        }

        let mut cv_b = Canvas::new(192, 192, 1.0).unwrap();
        assert!(draw_christmas_tree(
            &mut cv_b,
            ChristmasTreeOverlay::new(0.35),
            (0.0, 0.0)
        ));
        let frame_b = cv_b.into_frame();
        assert_ne!(frame_a.rgba, frame_b.rgba, "彩灯闪烁相位变化应有像素差异");

        let rig = RigPose::from_pose(&Pose::default());
        let look = crate::cat::Look::orange();
        let base = scene::render_rig_with_scene_overlays_ext(
            &rig,
            &look,
            None,
            None,
            None,
            2.0,
            &[],
            ShadowStyle::Dark,
            None,
            None,
            None,
            None,
            None,
            None,
            SceneStyle::default(),
            SceneOverlays::default(),
        )
        .unwrap();
        let with_tree = scene::render_rig_with_scene_overlays_ext(
            &rig,
            &look,
            None,
            None,
            None,
            2.0,
            &[],
            ShadowStyle::Dark,
            None,
            None,
            None,
            None,
            None,
            None,
            SceneStyle::default(),
            SceneOverlays {
                christmas_tree: Some(ChristmasTreeOverlay::new(0.25)),
                ..SceneOverlays::default()
            },
        )
        .unwrap();
        assert_premul_safe(&with_tree.frame.rgba);
        assert!(!with_tree.frame.diagnostics().is_clipped);
        assert_ne!(base.frame.rgba, with_tree.frame.rgba);
    }
}
