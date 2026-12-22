//! 午间微风飘叶矢量原语（ID-81）：以随正弦微风漂移旋转的橄榄鼠尾草色小叶、叶脉细线与轻盈淡风弧线呈现惬意午后微风。

use std::f32::consts::TAU;

use tiny_skia::{Path, PathBuilder, Transform};

use crate::canvas::Canvas;

use super::super::rgba;

/// 午间微风飘叶绘制参数。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BreezeLeafSpec {
    /// 归一化微风漂移相位（`0.0..=1.0`，超出自动钳位）。
    pub phase: f32,
    /// 整体可见度倍率 `0.0..=1.0`（`<= 0.0` 或非有限值时安全 no-op）。
    pub intensity: f32,
}

impl BreezeLeafSpec {
    /// 以默认 `intensity = 1.0` 构造指定漂移相位的微风飘叶规格。
    pub const fn new(phase: f32) -> Self {
        Self {
            phase,
            intensity: 1.0,
        }
    }

    /// 设置整体可见度倍率。
    pub const fn with_intensity(mut self, intensity: f32) -> Self {
        self.intensity = intensity;
        self
    }
}

/// 在 `anchor` 处绘制微风弧线与漂移旋转的小叶；非有限输入或零/负强度时安全返回 `false`。
pub fn draw_breeze_leaf(cv: &mut Canvas, spec: BreezeLeafSpec, anchor: (f32, f32)) -> bool {
    if !spec.phase.is_finite()
        || !spec.intensity.is_finite()
        || !anchor.0.is_finite()
        || !anchor.1.is_finite()
        || spec.intensity <= 0.0
    {
        return false;
    }

    let p = spec.phase.clamp(0.0, 1.0);
    let a = spec.intensity.clamp(0.0, 1.0);
    let base_t = Transform::from_translate(anchor.0, anchor.1);

    let leaf_fill = 0x9BB88E;
    let leaf_hi = 0xCFE0C2;
    let leaf_rim = 0x536D4B;
    let breeze_col = 0xDCEADC;
    let breeze_rim = 0x7A9B82;

    // 柔和首尾淡入淡出，端点仍保留可读的微风与小叶
    let env = if p < 0.14 {
        (0.50 + 0.50 * (p / 0.14)) * a
    } else if p > 0.82 {
        (0.42 + 0.58 * ((1.0 - p) / 0.18).clamp(0.0, 1.0)) * a
    } else {
        a
    };

    // 1. 两条轻盈淡风弧线
    let wind_shift = (p - 0.5) * 6.0;
    for (idx, (y_off, span, amp)) in [(-7.5f32, 16.5f32, 3.6f32), (8.2, 14.0, -2.8)]
        .into_iter()
        .enumerate()
    {
        let wa = env * (0.62 + 0.28 * ((p + idx as f32 * 0.35) * TAU).sin().abs());
        let mut pb = PathBuilder::new();
        pb.move_to(-span + wind_shift, y_off);
        pb.quad_to(
            wind_shift,
            y_off - amp,
            span + wind_shift,
            y_off + amp * 0.45,
        );
        if let Some(arc) = pb.finish() {
            cv.stroke(&arc, rgba(breeze_rim, (84.0 * wa) as u8), 2.3, base_t);
            cv.stroke(&arc, rgba(breeze_col, (220.0 * wa) as u8), 1.35, base_t);
        }
    }

    // 2. 沿正弦轨迹漂移并轻微旋转的橄榄鼠尾草色小叶
    let lx = (p - 0.5) * 14.0;
    let ly = (p * TAU).sin() * 4.4;
    let angle_deg = -18.0 + (p * TAU).cos() * 14.0;
    let leaf_t = Transform::from_rotate(angle_deg).post_translate(anchor.0 + lx, anchor.1 + ly);

    // 小叶柔影
    if let Some(shadow) = leaf_body_path() {
        let shadow_t = Transform::from_rotate(angle_deg)
            .post_translate(anchor.0 + lx + 0.8, anchor.1 + ly + 2.2);
        cv.fill(&shadow, rgba(0x3D4C38, (54.0 * env) as u8), shadow_t);
    }

    if let Some(leaf) = leaf_body_path() {
        cv.fill(&leaf, rgba(leaf_fill, (242.0 * env) as u8), leaf_t);
        cv.stroke(&leaf, rgba(leaf_rim, (224.0 * env) as u8), 1.3, leaf_t);
    }

    // 3. 叶片左上柔和亮边、叶脉细线与小叶柄
    let mut hi = PathBuilder::new();
    hi.move_to(-6.2, -1.8);
    hi.quad_to(0.0, -4.6, 5.8, -1.2);
    if let Some(path) = hi.finish() {
        cv.stroke(&path, rgba(leaf_hi, (185.0 * env) as u8), 1.2, leaf_t);
    }

    let mut vein = PathBuilder::new();
    vein.move_to(-11.2, 0.8);
    vein.quad_to(-1.8, -0.4, 8.2, -0.2);
    if let Some(path) = vein.finish() {
        cv.stroke(&path, rgba(leaf_rim, (190.0 * env) as u8), 1.05, leaf_t);
    }

    // 侧叶脉
    for (sx, sy, ex, ey) in [(-3.0f32, 0.0f32, -0.2f32, -2.8f32), (2.2, -0.2, 4.6, 2.3)] {
        let mut side = PathBuilder::new();
        side.move_to(sx, sy);
        side.line_to(ex, ey);
        if let Some(path) = side.finish() {
            cv.stroke(&path, rgba(leaf_rim, (145.0 * env) as u8), 0.8, leaf_t);
        }
    }

    true
}

fn leaf_body_path() -> Option<Path> {
    let mut pb = PathBuilder::new();
    pb.move_to(-8.6, 0.2);
    pb.cubic_to(-4.2, -6.2, 3.8, -6.4, 9.6, -0.4);
    pb.cubic_to(3.8, 5.8, -4.2, 5.8, -8.6, 0.2);
    pb.close();
    pb.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_premul_and_unclipped(frame: &crate::frame::Frame, label: &str) {
        let diag = frame.diagnostics();
        assert!(!diag.empty, "{label} 应产生可见像素");
        assert!(!diag.is_clipped, "{label} 不得触碰画布边缘裁切");
        for px in frame.rgba.chunks_exact(4) {
            assert!(
                px[0] <= px[3] && px[1] <= px[3] && px[2] <= px[3],
                "{label} 存在预乘越界像素：{px:?}"
            );
        }
    }

    #[test]
    fn breeze_leaf_guards_non_positive_and_non_finite_inputs() {
        let cases = [
            (BreezeLeafSpec::new(0.25).with_intensity(0.0), (48.0, 48.0)),
            (BreezeLeafSpec::new(0.25).with_intensity(-0.3), (48.0, 48.0)),
            (BreezeLeafSpec::new(f32::NAN), (48.0, 48.0)),
            (BreezeLeafSpec::new(f32::INFINITY), (48.0, 48.0)),
            (
                BreezeLeafSpec::new(0.5).with_intensity(f32::NEG_INFINITY),
                (48.0, 48.0),
            ),
            (BreezeLeafSpec::new(0.3), (f32::NAN, 48.0)),
            (BreezeLeafSpec::new(0.3), (48.0, f32::NEG_INFINITY)),
        ];
        for (spec, anchor) in cases {
            let mut cv = Canvas::new(96, 96, 2.0).unwrap();
            assert!(!draw_breeze_leaf(&mut cv, spec, anchor));
            assert!(cv.into_frame().diagnostics().empty);
        }
    }

    #[test]
    fn breeze_leaf_drifts_across_phases_at_2x_dpi() {
        let phases = [0.0f32, 0.35, 0.7, 1.0];
        let mut frames = Vec::new();
        for p in phases {
            let mut cv = Canvas::new(96, 96, 2.0).unwrap();
            assert!(draw_breeze_leaf(
                &mut cv,
                BreezeLeafSpec::new(p),
                (48.0, 48.0)
            ));
            let frame = cv.into_frame();
            assert_premul_and_unclipped(&frame, &format!("BreezeLeaf p={p}"));
            frames.push(frame);
        }

        // 0.0 / 0.35 / 0.7 / 1.0 相位间漂移与旋转必须可区分
        assert_ne!(frames[0].rgba, frames[1].rgba);
        assert_ne!(frames[1].rgba, frames[2].rgba);
        assert_ne!(frames[2].rgba, frames[3].rgba);

        // 有限越界 phase 自动钳位并与端点一致
        let mut cv_low = Canvas::new(96, 96, 2.0).unwrap();
        assert!(draw_breeze_leaf(
            &mut cv_low,
            BreezeLeafSpec::new(-0.3),
            (48.0, 48.0)
        ));
        assert_eq!(cv_low.into_frame().rgba, frames[0].rgba);

        let mut cv_high = Canvas::new(96, 96, 2.0).unwrap();
        assert!(draw_breeze_leaf(
            &mut cv_high,
            BreezeLeafSpec::new(1.5),
            (48.0, 48.0)
        ));
        assert_eq!(cv_high.into_frame().rgba, frames[3].rgba);
    }
}
