//! 晨光早安小太阳微芒矢量原语（ID-81）：以地平线柔雾小弧、暖桃金半圆日轮与五道律动短光芒传递轻柔晨间问候。

use std::f32::consts::{PI, TAU};

use tiny_skia::{Path, PathBuilder, Transform};

use crate::canvas::{self, Canvas};

use super::super::rgba;

/// 晨光早安小太阳绘制参数。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MorningSunSpec {
    /// 归一化光芒律动相位（`0.0..=1.0`，超出自动钳位）。
    pub phase: f32,
    /// 整体可见度倍率 `0.0..=1.0`（`<= 0.0` 或非有限值时安全 no-op）。
    pub intensity: f32,
}

impl MorningSunSpec {
    /// 以默认 `intensity = 1.0` 构造指定晨光相位的早安小太阳规格。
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

/// 在 `anchor`（地平线中心偏下位置）处绘制早安小太阳与五道短光芒；非有限输入或零/负强度时安全返回 `false`。
pub fn draw_morning_sun(cv: &mut Canvas, spec: MorningSunSpec, anchor: (f32, f32)) -> bool {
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

    let peach_gold = 0xFFBE7B;
    let sun_core = 0xFFE6AD;
    let sun_rim = 0xA8693A;
    let halo_col = 0xFFE8C8;
    let mist_col = 0xF8F0E6;
    let mist_rim = 0xBDA996;

    let horizon_y = 6.0;
    let lift = (p * PI).sin() * 1.8;
    let breath = 0.5 + 0.5 * (p * TAU).sin();

    // 1. 柔和晨曦底晕
    let halo_r = 16.5 + 3.2 * breath;
    if let Some(halo) = PathBuilder::from_circle(0.0, horizon_y - 3.5 - lift * 0.5, halo_r) {
        cv.fill(
            &halo,
            rgba(halo_col, (76.0 * a * (0.68 + 0.32 * breath)) as u8),
            t,
        );
    }

    // 2. 五道随 phase 温和律动的短光芒
    for i in 0..5 {
        let ang = -PI * 0.84 + (i as f32 / 4.0) * (PI * 0.68);
        let wave = 0.5 + 0.5 * ((p + i as f32 * 0.19) * TAU).sin();
        let r_in = 11.8 + wave * 1.1;
        let r_out = 16.0 + wave * 3.4;
        let (cs, sn) = (ang.cos(), ang.sin());
        let cy = horizon_y - lift * 0.45;
        let mut pb = PathBuilder::new();
        pb.move_to(cs * r_in, cy + sn * r_in);
        pb.line_to(cs * r_out, cy + sn * r_out);
        if let Some(ray) = pb.finish() {
            let ray_a = a * (0.58 + 0.42 * wave);
            cv.stroke(&ray, rgba(sun_rim, (96.0 * ray_a) as u8), 3.0, t);
            cv.stroke(&ray, rgba(sun_core, (238.0 * ray_a) as u8), 1.8, t);
        }
    }

    // 3. 暖桃金半圆日轮
    if let Some(sun) = sunrise_semicircle_path(0.0, horizon_y - lift * 0.35, 9.6) {
        cv.fill(&sun, rgba(peach_gold, (244.0 * a) as u8), t);
        cv.stroke(&sun, rgba(sun_rim, (220.0 * a) as u8), 1.3, t);
    }
    if let Some(inner) = sunrise_semicircle_path(0.0, horizon_y - lift * 0.35, 5.6) {
        cv.fill(&inner, rgba(sun_core, (175.0 * a) as u8), t);
    }

    // 4. 地平线柔雾小弧
    if let Some(mist) = canvas::oval(-16.5, horizon_y - 1.2, 16.5, horizon_y + 3.2) {
        cv.fill(&mist, rgba(mist_col, (235.0 * a) as u8), t);
    }
    let mut horizon = PathBuilder::new();
    horizon.move_to(-15.5, horizon_y + 0.4);
    horizon.quad_to(0.0, horizon_y - 1.8, 15.5, horizon_y + 0.4);
    if let Some(path) = horizon.finish() {
        cv.stroke(&path, rgba(mist_rim, (195.0 * a) as u8), 1.35, t);
    }

    true
}

fn sunrise_semicircle_path(cx: f32, cy: f32, r: f32) -> Option<Path> {
    let mut pb = PathBuilder::new();
    let steps = 14;
    for i in 0..=steps {
        let ang = -PI + (i as f32 / steps as f32) * PI;
        let px = cx + ang.cos() * r;
        let py = cy + ang.sin() * r;
        if i == 0 {
            pb.move_to(px, py);
        } else {
            pb.line_to(px, py);
        }
    }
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
    fn morning_sun_guards_non_positive_and_non_finite_inputs() {
        let cases = [
            (MorningSunSpec::new(0.25).with_intensity(0.0), (48.0, 50.0)),
            (MorningSunSpec::new(0.25).with_intensity(-0.3), (48.0, 50.0)),
            (MorningSunSpec::new(f32::NAN), (48.0, 50.0)),
            (MorningSunSpec::new(f32::INFINITY), (48.0, 50.0)),
            (
                MorningSunSpec::new(0.5).with_intensity(f32::NEG_INFINITY),
                (48.0, 50.0),
            ),
            (MorningSunSpec::new(0.3), (f32::NAN, 50.0)),
            (MorningSunSpec::new(0.3), (48.0, f32::NEG_INFINITY)),
        ];
        for (spec, anchor) in cases {
            let mut cv = Canvas::new(96, 96, 2.0).unwrap();
            assert!(!draw_morning_sun(&mut cv, spec, anchor));
            assert!(cv.into_frame().diagnostics().empty);
        }
    }

    #[test]
    fn morning_sun_pulses_rays_across_phases_at_2x_dpi() {
        let phases = [0.0f32, 0.35, 0.7, 1.0];
        let mut frames = Vec::new();
        for p in phases {
            let mut cv = Canvas::new(96, 96, 2.0).unwrap();
            assert!(draw_morning_sun(
                &mut cv,
                MorningSunSpec::new(p),
                (48.0, 50.0)
            ));
            let frame = cv.into_frame();
            assert_premul_and_unclipped(&frame, &format!("MorningSun p={p}"));
            frames.push(frame);
        }

        // 0.0 / 0.35 / 0.7 / 1.0 相位间光芒律动必须可区分
        assert_ne!(frames[0].rgba, frames[1].rgba);
        assert_ne!(frames[1].rgba, frames[2].rgba);
        assert_ne!(frames[2].rgba, frames[3].rgba);

        // 有限越界 phase 自动钳位并与端点一致
        let mut cv_low = Canvas::new(96, 96, 2.0).unwrap();
        assert!(draw_morning_sun(
            &mut cv_low,
            MorningSunSpec::new(-0.3),
            (48.0, 50.0)
        ));
        assert_eq!(cv_low.into_frame().rgba, frames[0].rgba);

        let mut cv_high = Canvas::new(96, 96, 2.0).unwrap();
        assert!(draw_morning_sun(
            &mut cv_high,
            MorningSunSpec::new(1.5),
            (48.0, 50.0)
        ));
        assert_eq!(cv_high.into_frame().rgba, frames[3].rgba);
    }
}
