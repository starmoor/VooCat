//! 休息提醒温水杯热气微图标矢量原语（ID-87）：以奶油白圆润陶瓷杯体、小杯柄、温茶水面高光与飘动热气曲线传递轻柔喝水休息提示。

use std::f32::consts::{PI, TAU};

use tiny_skia::{Path, PathBuilder, Transform};

use crate::canvas::{self, Canvas};

use super::super::rgba;

/// 休息提醒温水杯绘制参数。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RestCupSpec {
    /// 归一化热气飘动相位（`0.0..=1.0`，超出自动钳位）。
    pub phase: f32,
    /// 整体可见度倍率 `0.0..=1.0`（`<= 0.0` 或非有限值时安全 no-op）。
    pub intensity: f32,
}

impl RestCupSpec {
    /// 以默认 `intensity = 1.0` 构造指定热气相位的温水杯规格。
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

/// 在 `anchor`（杯身中心偏下位置）处绘制温水杯与热气；非有限输入或零/负强度时安全返回 `false`。
pub fn draw_rest_cup(cv: &mut Canvas, spec: RestCupSpec, anchor: (f32, f32)) -> bool {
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

    let ceramic = 0xFBF4E6;
    let ceramic_shade = 0xE8D8BF;
    let rim = 0x7A5E48;
    let tea = 0xD8A25A;
    let tea_hi = 0xF4D59A;
    let steam_col = 0xFFFFFF;

    // 1. 柔和桌面接触投影
    if let Some(shadow) = canvas::oval(-11.0, 9.6, 10.6, 13.8) {
        cv.fill(&shadow, rgba(0x3E2F23, (66.0 * a) as u8), t);
    }

    // 2. 右侧小陶瓷杯柄
    let mut handle = PathBuilder::new();
    handle.move_to(7.8, -1.6);
    handle.cubic_to(14.8, -1.8, 14.8, 6.2, 7.2, 6.0);
    if let Some(path) = handle.finish() {
        cv.stroke(&path, rgba(rim, (224.0 * a) as u8), 4.2, t);
        cv.stroke(&path, rgba(ceramic, (242.0 * a) as u8), 2.0, t);
    }

    // 3. 奶油白圆润陶瓷杯体
    if let Some(body) = cup_body_path() {
        cv.fill(&body, rgba(ceramic, (245.0 * a) as u8), t);
        if let Some(band) = cup_shade_band() {
            cv.fill(&band, rgba(ceramic_shade, (150.0 * a) as u8), t);
        }
        cv.stroke(&body, rgba(rim, (226.0 * a) as u8), 1.35, t);
    }
    // 杯身左侧柔和高光竖弧
    let mut shine = PathBuilder::new();
    shine.move_to(-6.2, 0.2);
    shine.quad_to(-6.0, 5.2, -4.4, 8.6);
    if let Some(path) = shine.finish() {
        cv.stroke(&path, rgba(0xFFFFFF, (195.0 * a) as u8), 1.6, t);
    }

    // 4. 杯口与温茶水面高光
    if let Some(mouth) = canvas::oval(-8.8, -6.2, 8.8, -1.4) {
        cv.fill(&mouth, rgba(ceramic, (246.0 * a) as u8), t);
        cv.stroke(&mouth, rgba(rim, (226.0 * a) as u8), 1.25, t);
    }
    if let Some(liquid) = canvas::oval(-6.9, -5.2, 6.9, -2.1) {
        cv.fill(&liquid, rgba(tea, (238.0 * a) as u8), t);
    }
    let mut ripple = PathBuilder::new();
    ripple.move_to(-4.2, -3.7);
    ripple.quad_to(-1.2, -4.6, 2.2, -3.5);
    if let Some(path) = ripple.finish() {
        cv.stroke(&path, rgba(tea_hi, (215.0 * a) as u8), 1.15, t);
    }

    // 5. 两条随 phase 飘动淡出的袅袅热气曲线
    let wisps = [(-3.0f32, 0.0f32, 10.5f32), (2.8, 0.42, 9.2)];
    for (base_x, offset, height) in wisps {
        let local_p = (p + offset).fract();
        let rise = local_p * 5.8;
        let sway = (local_p * TAU).sin() * 2.1;
        // 首尾柔滑淡入淡出，同时保持整体安静克制
        let wisp_alpha = a * (0.28 + 0.72 * (local_p * PI).sin());
        let y0 = -7.6 - rise * 0.45;
        let y1 = y0 - height;
        let mut pb = PathBuilder::new();
        pb.move_to(base_x, y0);
        pb.cubic_to(
            base_x - 2.6 + sway,
            y0 - height * 0.34,
            base_x + 2.6 - sway * 0.7,
            y0 - height * 0.68,
            base_x + sway * 0.6,
            y1,
        );
        if let Some(path) = pb.finish() {
            cv.stroke(&path, rgba(rim, (72.0 * wisp_alpha) as u8), 2.5, t);
            cv.stroke(&path, rgba(steam_col, (220.0 * wisp_alpha) as u8), 1.45, t);
        }
    }

    true
}

fn cup_body_path() -> Option<Path> {
    let mut pb = PathBuilder::new();
    pb.move_to(-8.8, -3.8);
    pb.cubic_to(-9.2, 6.2, -6.2, 11.4, 0.0, 11.4);
    pb.cubic_to(6.2, 11.4, 9.2, 6.2, 8.8, -3.8);
    pb.close();
    pb.finish()
}

fn cup_shade_band() -> Option<Path> {
    let mut pb = PathBuilder::new();
    pb.move_to(-7.4, 5.2);
    pb.quad_to(0.0, 8.2, 7.4, 5.2);
    pb.cubic_to(6.4, 9.4, 3.8, 11.1, 0.0, 11.1);
    pb.cubic_to(-3.8, 11.1, -6.4, 9.4, -7.4, 5.2);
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
    fn rest_cup_guards_non_positive_and_non_finite_inputs() {
        let cases = [
            (RestCupSpec::new(0.25).with_intensity(0.0), (48.0, 54.0)),
            (RestCupSpec::new(0.25).with_intensity(-0.3), (48.0, 54.0)),
            (RestCupSpec::new(f32::NAN), (48.0, 54.0)),
            (RestCupSpec::new(f32::INFINITY), (48.0, 54.0)),
            (
                RestCupSpec::new(0.5).with_intensity(f32::NEG_INFINITY),
                (48.0, 54.0),
            ),
            (RestCupSpec::new(0.3), (f32::NAN, 54.0)),
            (RestCupSpec::new(0.3), (48.0, f32::NEG_INFINITY)),
        ];
        for (spec, anchor) in cases {
            let mut cv = Canvas::new(96, 96, 2.0).unwrap();
            assert!(!draw_rest_cup(&mut cv, spec, anchor));
            assert!(cv.into_frame().diagnostics().empty);
        }
    }

    #[test]
    fn rest_cup_steam_evolves_cleanly_across_phases_at_2x_dpi() {
        let phases = [0.0f32, 0.35, 0.7, 1.0];
        let mut frames = Vec::new();
        for p in phases {
            let mut cv = Canvas::new(96, 96, 2.0).unwrap();
            assert!(draw_rest_cup(&mut cv, RestCupSpec::new(p), (48.0, 54.0)));
            let frame = cv.into_frame();
            assert_premul_and_unclipped(&frame, &format!("RestCup p={p}"));
            frames.push(frame);
        }

        // 0.0 / 0.35 / 0.7 / 1.0 相位间热气必须可区分
        assert_ne!(frames[0].rgba, frames[1].rgba);
        assert_ne!(frames[1].rgba, frames[2].rgba);
        assert_ne!(frames[2].rgba, frames[3].rgba);

        // 有限越界 phase 自动钳位并与端点一致
        let mut cv_low = Canvas::new(96, 96, 2.0).unwrap();
        assert!(draw_rest_cup(
            &mut cv_low,
            RestCupSpec::new(-0.4),
            (48.0, 54.0)
        ));
        assert_eq!(cv_low.into_frame().rgba, frames[0].rgba);

        let mut cv_high = Canvas::new(96, 96, 2.0).unwrap();
        assert!(draw_rest_cup(
            &mut cv_high,
            RestCupSpec::new(1.6),
            (48.0, 54.0)
        ));
        assert_eq!(cv_high.into_frame().rgba, frames[3].rgba);
    }
}
