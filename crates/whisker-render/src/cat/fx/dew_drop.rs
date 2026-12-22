//! 晨光叶尖晨露微光矢量原语（ID-81）：以柔嫩薄荷叶尖小弧、晶莹浅蓝白水滴、高光点与闪烁十字晨光微芒呈现清晨小憩气息。

use std::f32::consts::TAU;

use tiny_skia::{Path, PathBuilder, Transform};

use crate::canvas::Canvas;

use super::super::rgba;

/// 晨光叶尖晨露微光绘制参数。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DewDropSpec {
    /// 归一化晨光闪烁相位（`0.0..=1.0`，超出自动钳位）。
    pub phase: f32,
    /// 整体可见度倍率 `0.0..=1.0`（`<= 0.0` 或非有限值时安全 no-op）。
    pub intensity: f32,
}

impl DewDropSpec {
    /// 以默认 `intensity = 1.0` 构造指定晨光相位的晨露规格。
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

/// 在 `anchor` 处绘制叶尖晨露与十字晨光微芒；非有限输入或零/负强度时安全返回 `false`。
pub fn draw_dew_drop(cv: &mut Canvas, spec: DewDropSpec, anchor: (f32, f32)) -> bool {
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
    let t = Transform::from_translate(anchor.0, anchor.1);

    let leaf_fill = 0x8CD1A6;
    let leaf_hi = 0xC6F0D4;
    let leaf_rim = 0x467E5D;
    let dew_fill = 0xCBEAFF;
    let dew_rim = 0x5285A6;
    let halo_col = 0xE8F6FF;
    let glint_gold = 0xFFF2C2;

    // 柔和晨光呼吸与水滴微颤
    let shimmer = 0.5 + 0.5 * (p * TAU).sin();
    let bob = (p * TAU).cos() * 0.9;
    let drop_y = 6.2 + bob * 0.65;

    // 1. 浅蓝白柔和晨光底晕
    let halo_r = 12.2 + 2.4 * shimmer;
    if let Some(halo) = PathBuilder::from_circle(2.2, drop_y - 1.5, halo_r) {
        cv.fill(
            &halo,
            rgba(halo_col, (76.0 * a * (0.68 + 0.32 * shimmer)) as u8),
            t,
        );
    }

    // 2. 柔嫩薄荷叶尖小弧
    if let Some(leaf) = leaf_tip_path() {
        cv.fill(&leaf, rgba(leaf_fill, (242.0 * a) as u8), t);
        cv.stroke(&leaf, rgba(leaf_rim, (226.0 * a) as u8), 1.3, t);
    }
    let mut vein = PathBuilder::new();
    vein.move_to(-11.2, -9.2);
    vein.quad_to(-2.2, -7.8, 3.8, -1.2);
    if let Some(path) = vein.finish() {
        cv.stroke(&path, rgba(leaf_hi, (215.0 * a) as u8), 1.25, t);
    }

    // 3. 晶莹浅蓝白水滴
    if let Some(drop) = dewdrop_path(4.2, drop_y, 5.4 + 0.45 * shimmer) {
        cv.fill(&drop, rgba(dew_fill, (238.0 * a) as u8), t);
        cv.stroke(&drop, rgba(dew_rim, (210.0 * a) as u8), 1.15, t);
    }
    // 水滴左上高光点
    if let Some(dot) = PathBuilder::from_circle(2.4, drop_y + 0.6, 1.45) {
        cv.fill(&dot, rgba(0xFFFFFF, (235.0 * a) as u8), t);
    }
    if let Some(tiny) = PathBuilder::from_circle(4.6, drop_y + 2.8, 0.85) {
        cv.fill(&tiny, rgba(0xFFFFFF, (190.0 * a) as u8), t);
    }

    // 4. 随 phase 闪烁的十字晨光微芒
    let glint_outer = 4.6 + 2.2 * shimmer;
    let glint_inner = glint_outer * 0.28;
    let glint_alpha = a * (0.48 + 0.52 * shimmer);
    if let Some(star) = cross_glint_path(-1.8, drop_y - 1.2, glint_outer, glint_inner) {
        cv.fill(&star, rgba(glint_gold, (240.0 * glint_alpha) as u8), t);
        cv.stroke(&star, rgba(0xFFFFFF, (215.0 * glint_alpha) as u8), 0.55, t);
    }

    true
}

fn leaf_tip_path() -> Option<Path> {
    let mut pb = PathBuilder::new();
    pb.move_to(-13.8, -10.8);
    pb.quad_to(-1.5, -14.8, 5.8, -0.4);
    pb.quad_to(-6.2, -0.8, -13.8, -10.8);
    pb.close();
    pb.finish()
}

fn dewdrop_path(cx: f32, cy: f32, r: f32) -> Option<Path> {
    let mut pb = PathBuilder::new();
    pb.move_to(cx, cy - r * 1.18);
    pb.cubic_to(
        cx + r * 0.96,
        cy - r * 0.14,
        cx + r * 0.92,
        cy + r * 0.94,
        cx,
        cy + r * 0.94,
    );
    pb.cubic_to(
        cx - r * 0.92,
        cy + r * 0.94,
        cx - r * 0.96,
        cy - r * 0.14,
        cx,
        cy - r * 1.18,
    );
    pb.close();
    pb.finish()
}

fn cross_glint_path(cx: f32, cy: f32, outer: f32, inner: f32) -> Option<Path> {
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
    fn dew_drop_guards_non_positive_and_non_finite_inputs() {
        let cases = [
            (DewDropSpec::new(0.25).with_intensity(0.0), (48.0, 48.0)),
            (DewDropSpec::new(0.25).with_intensity(-0.3), (48.0, 48.0)),
            (DewDropSpec::new(f32::NAN), (48.0, 48.0)),
            (DewDropSpec::new(f32::INFINITY), (48.0, 48.0)),
            (
                DewDropSpec::new(0.5).with_intensity(f32::NEG_INFINITY),
                (48.0, 48.0),
            ),
            (DewDropSpec::new(0.3), (f32::NAN, 48.0)),
            (DewDropSpec::new(0.3), (48.0, f32::NEG_INFINITY)),
        ];
        for (spec, anchor) in cases {
            let mut cv = Canvas::new(96, 96, 2.0).unwrap();
            assert!(!draw_dew_drop(&mut cv, spec, anchor));
            assert!(cv.into_frame().diagnostics().empty);
        }
    }

    #[test]
    fn dew_drop_glints_across_phases_at_2x_dpi() {
        let phases = [0.0f32, 0.35, 0.7, 1.0];
        let mut frames = Vec::new();
        for p in phases {
            let mut cv = Canvas::new(96, 96, 2.0).unwrap();
            assert!(draw_dew_drop(&mut cv, DewDropSpec::new(p), (48.0, 48.0)));
            let frame = cv.into_frame();
            assert_premul_and_unclipped(&frame, &format!("DewDrop p={p}"));
            frames.push(frame);
        }

        // 0.0 / 0.35 / 0.7 / 1.0 相位间晨光微芒与水滴位置必须可区分
        assert_ne!(frames[0].rgba, frames[1].rgba);
        assert_ne!(frames[1].rgba, frames[2].rgba);
        assert_ne!(frames[2].rgba, frames[3].rgba);

        // 有限越界 phase 自动钳位并与端点一致
        let mut cv_low = Canvas::new(96, 96, 2.0).unwrap();
        assert!(draw_dew_drop(
            &mut cv_low,
            DewDropSpec::new(-0.2),
            (48.0, 48.0)
        ));
        assert_eq!(cv_low.into_frame().rgba, frames[0].rgba);

        let mut cv_high = Canvas::new(96, 96, 2.0).unwrap();
        assert!(draw_dew_drop(
            &mut cv_high,
            DewDropSpec::new(1.3),
            (48.0, 48.0)
        ));
        assert_eq!(cv_high.into_frame().rgba, frames[3].rgba);
    }
}
