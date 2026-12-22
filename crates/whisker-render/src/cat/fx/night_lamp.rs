//! 睡前晚安小台灯暖光矢量原语（ID-81）：以暖木底座、细灯杆、柔和奶黄灯罩与呼吸感暖橙光晕呈现安静的晚安灯火。

use std::f32::consts::TAU;

use tiny_skia::{Path, PathBuilder, Transform};

use crate::canvas::{self, Canvas};

use super::super::rgba;

/// 睡前晚安小台灯绘制参数。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NightLampSpec {
    /// 归一化呼吸相位（`0.0..=1.0`，超出自动钳位）。
    pub phase: f32,
    /// 整体可见度倍率 `0.0..=1.0`（`<= 0.0` 或非有限值时安全 no-op）。
    pub intensity: f32,
}

impl NightLampSpec {
    /// 以默认 `intensity = 1.0` 构造指定呼吸相位的小台灯规格。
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

/// 在 `anchor`（底座中心偏上位置）处绘制晚安小台灯；非有限输入或零/负强度时安全返回 `false`。
pub fn draw_night_lamp(cv: &mut Canvas, spec: NightLampSpec, anchor: (f32, f32)) -> bool {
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

    // 平滑周期呼吸曲线：0.0 与 1.0 无缝衔接，0.25 达到柔和暖峰，0.75 最安静
    let breath = 0.5 + 0.5 * (p * TAU).sin();
    let aura_alpha = a * (0.62 + 0.38 * breath);

    // 1. 随 phase 呼吸的暖橙外/内双层柔光光晕
    let outer_r = 16.0 + 4.4 * breath;
    if let Some(outer_halo) = PathBuilder::from_circle(0.0, -5.5, outer_r) {
        cv.fill(&outer_halo, rgba(0xF7B866, (68.0 * aura_alpha) as u8), t);
    }
    let mid_r = 10.8 + 2.8 * breath;
    if let Some(mid_halo) = PathBuilder::from_circle(0.0, -5.0, mid_r) {
        cv.fill(&mid_halo, rgba(0xFFE29E, (96.0 * aura_alpha) as u8), t);
    }

    // 2. 底座柔和接触阴影
    if let Some(shadow) = canvas::oval(-10.5, 11.2, 10.5, 15.2) {
        cv.fill(&shadow, rgba(0x3B2B1E, (68.0 * a) as u8), t);
    }

    // 3. 暖木底座（圆润托盘 + 顶部高光）
    if let Some(base) = canvas::oval(-8.5, 9.2, 8.5, 13.8) {
        cv.fill(&base, rgba(0xA8764C, (242.0 * a) as u8), t);
        cv.stroke(&base, rgba(0x5E3E26, (228.0 * a) as u8), 1.35, t);
    }
    if let Some(base_hi) = canvas::oval(-5.4, 9.9, 5.4, 11.5) {
        cv.fill(&base_hi, rgba(0xCE9C6E, (185.0 * a) as u8), t);
    }

    // 4. 细灯杆与小拉链开关
    let mut stem = PathBuilder::new();
    stem.move_to(0.0, 10.2);
    stem.line_to(0.0, -1.8);
    if let Some(path) = stem.finish() {
        cv.stroke(&path, rgba(0x5E3E26, (220.0 * a) as u8), 3.4, t);
        cv.stroke(&path, rgba(0xDFBC7A, (240.0 * a) as u8), 1.6, t);
    }
    let mut cord = PathBuilder::new();
    cord.move_to(3.8, 0.2);
    cord.line_to(3.8, 4.6);
    if let Some(path) = cord.finish() {
        cv.stroke(&path, rgba(0x7A5636, (190.0 * a) as u8), 0.9, t);
    }
    if let Some(bead) = PathBuilder::from_circle(3.8, 5.2, 1.2) {
        cv.fill(&bead, rgba(0xF5D27E, (238.0 * a) as u8), t);
        cv.stroke(&bead, rgba(0x5E3E26, (190.0 * a) as u8), 0.7, t);
    }

    // 5. 灯罩下方微露暖黄灯泡光弧
    if let Some(bulb) = canvas::oval(-3.4, -2.0, 3.4, 2.2) {
        cv.fill(&bulb, rgba(0xFFEFA8, (235.0 * aura_alpha) as u8), t);
    }

    // 6. 柔和奶黄梯形灯罩
    if let Some(shade) = lampshade_path() {
        cv.fill(&shade, rgba(0xFFF0BE, (244.0 * a) as u8), t);
        if let Some(band) = lower_shade_band() {
            cv.fill(&band, rgba(0xF5D27E, (145.0 * a) as u8), t);
        }
        cv.stroke(&shade, rgba(0x7A5636, (224.0 * a) as u8), 1.35, t);
    }
    // 灯罩左侧柔和高光
    let mut hi = PathBuilder::new();
    hi.move_to(-4.6, -11.4);
    hi.line_to(-6.9, -2.6);
    if let Some(path) = hi.finish() {
        cv.stroke(&path, rgba(0xFFFDF0, (210.0 * a) as u8), 1.5, t);
    }

    true
}

fn lampshade_path() -> Option<Path> {
    let mut pb = PathBuilder::new();
    pb.move_to(-6.6, -13.2);
    pb.quad_to(0.0, -14.8, 6.6, -13.2);
    pb.line_to(10.6, -1.4);
    pb.quad_to(0.0, 1.2, -10.6, -1.4);
    pb.close();
    pb.finish()
}

fn lower_shade_band() -> Option<Path> {
    let mut pb = PathBuilder::new();
    pb.move_to(-9.5, -4.6);
    pb.quad_to(0.0, -2.6, 9.5, -4.6);
    pb.line_to(10.4, -1.4);
    pb.quad_to(0.0, 1.0, -10.4, -1.4);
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
    fn night_lamp_guards_non_positive_and_non_finite_inputs() {
        let cases = [
            (NightLampSpec::new(0.25).with_intensity(0.0), (48.0, 48.0)),
            (NightLampSpec::new(0.25).with_intensity(-0.4), (48.0, 48.0)),
            (NightLampSpec::new(f32::NAN), (48.0, 48.0)),
            (NightLampSpec::new(f32::INFINITY), (48.0, 48.0)),
            (
                NightLampSpec::new(0.5).with_intensity(f32::NEG_INFINITY),
                (48.0, 48.0),
            ),
            (NightLampSpec::new(0.3), (f32::NAN, 48.0)),
            (NightLampSpec::new(0.3), (48.0, f32::INFINITY)),
        ];
        for (spec, anchor) in cases {
            let mut cv = Canvas::new(96, 96, 2.0).unwrap();
            assert!(!draw_night_lamp(&mut cv, spec, anchor));
            assert!(cv.into_frame().diagnostics().empty);
        }
    }

    #[test]
    fn night_lamp_breathes_smoothly_across_phases_at_2x_dpi() {
        let phases = [0.0f32, 0.25, 0.5, 0.75, 1.0];
        let mut frames = Vec::new();
        for p in phases {
            let mut cv = Canvas::new(96, 96, 2.0).unwrap();
            assert!(draw_night_lamp(
                &mut cv,
                NightLampSpec::new(p),
                (48.0, 50.0)
            ));
            let frame = cv.into_frame();
            assert_premul_and_unclipped(&frame, &format!("NightLamp p={p}"));
            frames.push(frame);
        }

        // 相邻四分之一周期呼吸必须可区分，0.0 与 1.0 无缝循环
        assert_ne!(frames[0].rgba, frames[1].rgba);
        assert_ne!(frames[1].rgba, frames[2].rgba);
        assert_ne!(frames[2].rgba, frames[3].rgba);
        assert_ne!(frames[3].rgba, frames[4].rgba);

        // 呼吸峰值（0.25）的可见 alpha 总量应高于谷值（0.75）
        let sum_alpha = |f: &crate::frame::Frame| -> u64 {
            f.rgba.chunks_exact(4).map(|px| px[3] as u64).sum()
        };
        assert!(
            sum_alpha(&frames[1]) > sum_alpha(&frames[3]),
            "phase=0.25 暖光峰值 alpha 总量应大于 phase=0.75 谷值"
        );

        // 有限越界 phase 自动钳位并与端点一致
        let mut cv_low = Canvas::new(96, 96, 2.0).unwrap();
        assert!(draw_night_lamp(
            &mut cv_low,
            NightLampSpec::new(-0.5),
            (48.0, 50.0)
        ));
        assert_eq!(cv_low.into_frame().rgba, frames[0].rgba);

        let mut cv_high = Canvas::new(96, 96, 2.0).unwrap();
        assert!(draw_night_lamp(
            &mut cv_high,
            NightLampSpec::new(1.5),
            (48.0, 50.0)
        ));
        assert_eq!(cv_high.into_frame().rgba, frames[4].rgba);
    }
}
