//! 久坐舒展弧光微特效矢量原语（ID-87）：以左右对称的柔和薄荷奶油双弧线与两颗轻盈舒展微星随相位温和舒展并渐隐。

use std::f32::consts::TAU;

use tiny_skia::{Path, PathBuilder, Transform};

use crate::canvas::Canvas;

use super::super::rgba;

/// 久坐舒展弧光绘制参数。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StretchArcSpec {
    /// 归一化舒展相位（`0.0..=1.0`，超出自动钳位）。
    pub phase: f32,
    /// 整体可见度倍率 `0.0..=1.0`（`<= 0.0` 或非有限值时安全 no-op）。
    pub intensity: f32,
}

impl StretchArcSpec {
    /// 以默认 `intensity = 1.0` 构造指定舒展相位的弧光规格。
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

/// 在 `anchor` 处绘制左右对称薄荷奶油舒展弧光与微星；非有限输入或零/负强度时安全返回 `false`。
pub fn draw_stretch_arc(cv: &mut Canvas, spec: StretchArcSpec, anchor: (f32, f32)) -> bool {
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

    let mint = 0x96D6B8;
    let cream = 0xF2FBF5;
    let rim = 0x4E806A;
    let star_gold = 0xFFF2C6;

    // 舒缓向外舒展并在末段柔和渐隐，首尾保留轻盈可读像素
    let spread = 1.0 - (1.0 - p) * (1.0 - p);
    let fade = if p < 0.16 {
        (0.45 + 0.55 * (p / 0.16)) * a
    } else if p > 0.68 {
        (0.24 + 0.76 * ((1.0 - p) / 0.32).clamp(0.0, 1.0)) * a
    } else {
        a
    };

    // 1. 左右对称薄荷奶油双弧线
    for side in [-1.0f32, 1.0] {
        // 内层柔和弧线
        let x_in = side * (9.5 + 5.5 * spread);
        let y_lift = -1.5 - 2.8 * spread;
        let mut inner = PathBuilder::new();
        inner.move_to(x_in, -8.5 + y_lift * 0.4);
        inner.quad_to(
            x_in + side * (5.2 + 2.4 * spread),
            y_lift,
            x_in + side * 0.8,
            8.5 + y_lift * 0.3,
        );
        if let Some(path) = inner.finish() {
            cv.stroke(&path, rgba(rim, (105.0 * fade) as u8), 3.2, t);
            cv.stroke(&path, rgba(mint, (228.0 * fade) as u8), 2.0, t);
        }

        // 外层更轻盈的奶油高光弧线
        let x_out = side * (15.5 + 8.5 * spread);
        let mut outer = PathBuilder::new();
        outer.move_to(x_out, -11.5 + y_lift * 0.55);
        outer.quad_to(
            x_out + side * (6.2 + 3.0 * spread),
            y_lift * 0.9,
            x_out + side * 0.9,
            11.0 + y_lift * 0.25,
        );
        if let Some(path) = outer.finish() {
            cv.stroke(&path, rgba(rim, (72.0 * fade) as u8), 2.6, t);
            cv.stroke(&path, rgba(cream, (236.0 * fade) as u8), 1.45, t);
        }
    }

    // 2. 两颗左右对称轻盈舒展微星
    let tw = 0.55 + 0.45 * (p * TAU).sin().abs();
    let stars = [
        (
            -1.0f32,
            13.0 + 7.2 * spread,
            -13.5 - 4.0 * spread,
            3.6,
            star_gold,
        ),
        (
            1.0f32,
            14.2 + 7.6 * spread,
            -12.0 - 4.4 * spread,
            3.1,
            cream,
        ),
    ];
    for (side, dx, sy, base_r, hex) in stars {
        let sx = side * dx;
        let r = base_r * (0.78 + 0.28 * tw);
        if let Some(star) = sparkle_path(sx, sy, r, r * 0.34) {
            cv.fill(
                &star,
                rgba(hex, (238.0 * fade * (0.62 + 0.38 * tw)) as u8),
                t,
            );
            cv.stroke(&star, rgba(rim, (118.0 * fade * tw) as u8), 0.6, t);
        }
    }

    true
}

fn sparkle_path(cx: f32, cy: f32, outer: f32, inner: f32) -> Option<Path> {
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
    fn stretch_arc_guards_non_positive_and_non_finite_inputs() {
        let cases = [
            (StretchArcSpec::new(0.25).with_intensity(0.0), (48.0, 50.0)),
            (StretchArcSpec::new(0.25).with_intensity(-0.4), (48.0, 50.0)),
            (StretchArcSpec::new(f32::NAN), (48.0, 50.0)),
            (StretchArcSpec::new(f32::INFINITY), (48.0, 50.0)),
            (
                StretchArcSpec::new(0.5).with_intensity(f32::NEG_INFINITY),
                (48.0, 50.0),
            ),
            (StretchArcSpec::new(0.3), (f32::NAN, 50.0)),
            (StretchArcSpec::new(0.3), (48.0, f32::NEG_INFINITY)),
        ];
        for (spec, anchor) in cases {
            let mut cv = Canvas::new(96, 96, 2.0).unwrap();
            assert!(!draw_stretch_arc(&mut cv, spec, anchor));
            assert!(cv.into_frame().diagnostics().empty);
        }
    }

    #[test]
    fn stretch_arc_expands_and_fades_across_phases_at_2x_dpi() {
        let phases = [0.0f32, 0.35, 0.7, 1.0];
        let mut frames = Vec::new();
        for p in phases {
            let mut cv = Canvas::new(96, 96, 2.0).unwrap();
            assert!(draw_stretch_arc(
                &mut cv,
                StretchArcSpec::new(p),
                (48.0, 50.0)
            ));
            let frame = cv.into_frame();
            assert_premul_and_unclipped(&frame, &format!("StretchArc p={p}"));
            frames.push(frame);
        }

        // 0.0 / 0.35 / 0.7 / 1.0 相位间弧光必须可区分
        assert_ne!(frames[0].rgba, frames[1].rgba);
        assert_ne!(frames[1].rgba, frames[2].rgba);
        assert_ne!(frames[2].rgba, frames[3].rgba);

        // 末段渐隐：phase=0.35 的 alpha 总量高于 phase=1.0
        let sum_alpha = |f: &crate::frame::Frame| -> u64 {
            f.rgba.chunks_exact(4).map(|px| px[3] as u64).sum()
        };
        assert!(
            sum_alpha(&frames[1]) > sum_alpha(&frames[3]),
            "phase=0.35 舒展峰值 alpha 总量应高于 phase=1.0 渐隐态"
        );

        // 有限越界 phase 自动钳位并与端点一致
        let mut cv_low = Canvas::new(96, 96, 2.0).unwrap();
        assert!(draw_stretch_arc(
            &mut cv_low,
            StretchArcSpec::new(-0.3),
            (48.0, 50.0)
        ));
        assert_eq!(cv_low.into_frame().rgba, frames[0].rgba);

        let mut cv_high = Canvas::new(96, 96, 2.0).unwrap();
        assert!(draw_stretch_arc(
            &mut cv_high,
            StretchArcSpec::new(1.4),
            (48.0, 50.0)
        ));
        assert_eq!(cv_high.into_frame().rgba, frames[3].rgba);
    }
}
