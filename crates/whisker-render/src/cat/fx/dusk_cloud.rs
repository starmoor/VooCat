//! 黄昏晚霞小云朵矢量原语（ID-81）：以柔杏桃粉与淡薰衣草双层叠云朵、顶部暖金晚霞边高光与轻缓水平漂移呼吸感营造傍晚陪伴氛围。

use std::f32::consts::TAU;

use tiny_skia::{Path, PathBuilder, Transform};

use crate::canvas::{self, Canvas};

use super::super::rgba;

/// 黄昏晚霞小云朵绘制参数。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DuskCloudSpec {
    /// 归一化漂移呼吸相位（`0.0..=1.0`，超出自动钳位）。
    pub phase: f32,
    /// 整体可见度倍率 `0.0..=1.0`（`<= 0.0` 或非有限值时安全 no-op）。
    pub intensity: f32,
}

impl DuskCloudSpec {
    /// 以默认 `intensity = 1.0` 构造指定相位的晚霞小云朵规格。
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

/// 在 `anchor` 处绘制双层晚霞小云朵与暖金顶缘高光；非有限输入或零/负强度时安全返回 `false`。
pub fn draw_dusk_cloud(cv: &mut Canvas, spec: DuskCloudSpec, anchor: (f32, f32)) -> bool {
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

    // 柔和呼吸淡入淡出，端点仍保留清晰可读的晚霞云轮廓
    let breath = 0.78 + 0.22 * (p * TAU).sin();
    let edge_fade = if p < 0.14 {
        0.58 + 0.42 * (p / 0.14)
    } else if p > 0.84 {
        0.52 + 0.48 * ((1.0 - p) / 0.16).clamp(0.0, 1.0)
    } else {
        1.0
    };
    let env = (a * edge_fade * breath).clamp(0.0, 1.0);

    // 轻缓水平漂移与微幅上下起伏
    let drift_x = (p - 0.5) * 9.0;
    let bob_y = (p * TAU).cos() * 1.4;
    let back_t = Transform::from_translate(
        anchor.0 + 7.5 + drift_x * 0.65,
        anchor.1 - 5.2 - bob_y * 0.6,
    );
    let front_t = Transform::from_translate(anchor.0 - 2.0 + drift_x, anchor.1 + 2.8 + bob_y);

    // 晚霞配色：柔杏桃粉、淡薰衣草与暖金顶缘高光
    let halo_col = 0xFAD4B8;
    let lav_fill = 0xD4C7E3;
    let lav_shade = 0xB8A6CE;
    let lav_rim = 0x7E6D99;
    let peach_fill = 0xF8C3AB;
    let peach_shade = 0xEDA19B;
    let peach_rim = 0x99655D;
    let gold_hi = 0xFFE3A6;
    let gold_soft = 0xFFCA7A;

    // 1. 底部暖金杏色柔光晕，衬托傍晚天色氛围
    let halo_t = Transform::from_translate(anchor.0 + drift_x * 0.8, anchor.1);
    if let Some(halo) = canvas::oval(-23.0, -13.0, 25.0, 13.0) {
        cv.fill(&halo, rgba(halo_col, (56.0 * env) as u8), halo_t);
    }

    // 2. 后层淡薰衣草小云朵
    if let Some(back_cloud) = back_cloud_path() {
        cv.fill(&back_cloud, rgba(lav_fill, (224.0 * env) as u8), back_t);
        if let Some(shade) = canvas::oval(-10.5, -1.5, 11.5, 5.2) {
            cv.fill(&shade, rgba(lav_shade, (108.0 * env) as u8), back_t);
        }
        cv.stroke(&back_cloud, rgba(lav_rim, (168.0 * env) as u8), 1.2, back_t);
    }
    // 后层顶部淡暖金高光弧
    let mut back_hi = PathBuilder::new();
    back_hi.move_to(-6.2, -5.0);
    back_hi.quad_to(-1.0, -8.8, 4.6, -5.8);
    if let Some(path) = back_hi.finish() {
        cv.stroke(&path, rgba(gold_soft, (165.0 * env) as u8), 1.35, back_t);
    }

    // 3. 前层柔杏桃粉主云朵与软影
    if let Some(front_shadow) = front_cloud_path() {
        let shadow_t = Transform::from_translate(anchor.0 - 1.2 + drift_x, anchor.1 + 4.8 + bob_y);
        cv.fill(&front_shadow, rgba(0x5E4352, (44.0 * env) as u8), shadow_t);
    }
    if let Some(front_cloud) = front_cloud_path() {
        cv.fill(&front_cloud, rgba(peach_fill, (242.0 * env) as u8), front_t);
        if let Some(blush) = canvas::oval(-13.8, -0.5, 14.0, 6.2) {
            cv.fill(&blush, rgba(peach_shade, (124.0 * env) as u8), front_t);
        }
        cv.stroke(
            &front_cloud,
            rgba(peach_rim, (196.0 * env) as u8),
            1.35,
            front_t,
        );
    }

    // 4. 主云朵顶部暖金晚霞边高光
    for (x0, y0, cx, cy, x1, y1, w, alpha_k) in [
        (
            -9.8f32, -3.6f32, -4.4f32, -9.8f32, 2.2f32, -6.2f32, 1.9f32, 212.0f32,
        ),
        (2.8, -5.6, 7.2, -8.4, 11.4, -3.4, 1.45, 178.0),
    ] {
        let mut hi = PathBuilder::new();
        hi.move_to(x0, y0);
        hi.quad_to(cx, cy, x1, y1);
        if let Some(path) = hi.finish() {
            cv.stroke(&path, rgba(gold_hi, (alpha_k * env) as u8), w, front_t);
        }
    }

    // 5. 云边暖金微光点缀
    for (sx, sy, r, ak) in [
        (-14.5f32, -6.5f32, 1.3f32, 195.0f32),
        (16.8, -8.2, 1.05, 170.0),
    ] {
        let spark_a = env * (0.65 + 0.35 * ((p + sx * 0.03) * TAU).sin().abs());
        if let Some(dot) = PathBuilder::from_circle(sx, sy, r) {
            cv.fill(&dot, rgba(gold_hi, (ak * spark_a) as u8), halo_t);
        }
    }

    true
}

fn back_cloud_path() -> Option<Path> {
    let mut pb = PathBuilder::new();
    pb.move_to(-10.2, 4.6);
    pb.cubic_to(-13.4, 4.4, -14.0, -0.6, -10.2, -1.6);
    pb.cubic_to(-9.8, -5.8, -4.8, -8.2, -0.6, -5.8);
    pb.cubic_to(2.8, -8.4, 8.6, -6.2, 8.8, -1.8);
    pb.cubic_to(12.6, -1.0, 12.6, 4.4, 8.8, 4.6);
    pb.close();
    pb.finish()
}

fn front_cloud_path() -> Option<Path> {
    let mut pb = PathBuilder::new();
    pb.move_to(-13.2, 6.0);
    pb.cubic_to(-17.4, 5.8, -17.8, -0.4, -13.0, -1.4);
    pb.cubic_to(-12.2, -7.2, -5.6, -10.6, -0.4, -7.2);
    pb.cubic_to(3.8, -10.2, 10.6, -7.4, 11.0, -2.0);
    pb.cubic_to(16.0, -1.0, 16.0, 5.8, 11.2, 6.0);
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
    fn dusk_cloud_guards_non_positive_and_non_finite_inputs() {
        let cases = [
            (DuskCloudSpec::new(0.25).with_intensity(0.0), (48.0, 48.0)),
            (DuskCloudSpec::new(0.25).with_intensity(-0.4), (48.0, 48.0)),
            (DuskCloudSpec::new(f32::NAN), (48.0, 48.0)),
            (DuskCloudSpec::new(f32::INFINITY), (48.0, 48.0)),
            (
                DuskCloudSpec::new(0.5).with_intensity(f32::NEG_INFINITY),
                (48.0, 48.0),
            ),
            (DuskCloudSpec::new(0.3), (f32::NAN, 48.0)),
            (DuskCloudSpec::new(0.3), (48.0, f32::NEG_INFINITY)),
        ];
        for (spec, anchor) in cases {
            let mut cv = Canvas::new(96, 96, 2.0).unwrap();
            assert!(!draw_dusk_cloud(&mut cv, spec, anchor));
            assert!(cv.into_frame().diagnostics().empty);
        }
    }

    #[test]
    fn dusk_cloud_drifts_across_phases_at_2x_dpi() {
        let phases = [0.0f32, 0.35, 0.7, 1.0];
        let mut frames = Vec::new();
        for p in phases {
            let mut cv = Canvas::new(96, 96, 2.0).unwrap();
            assert!(draw_dusk_cloud(
                &mut cv,
                DuskCloudSpec::new(p),
                (48.0, 48.0)
            ));
            let frame = cv.into_frame();
            assert_premul_and_unclipped(&frame, &format!("DuskCloud p={p}"));
            frames.push(frame);
        }

        // 0.0 / 0.35 / 0.7 / 1.0 相位间漂移与呼吸透明度必须可区分
        assert_ne!(frames[0].rgba, frames[1].rgba);
        assert_ne!(frames[1].rgba, frames[2].rgba);
        assert_ne!(frames[2].rgba, frames[3].rgba);

        // 有限越界 phase 自动钳位并与端点一致
        let mut cv_low = Canvas::new(96, 96, 2.0).unwrap();
        assert!(draw_dusk_cloud(
            &mut cv_low,
            DuskCloudSpec::new(-0.3),
            (48.0, 48.0)
        ));
        assert_eq!(cv_low.into_frame().rgba, frames[0].rgba);

        let mut cv_high = Canvas::new(96, 96, 2.0).unwrap();
        assert!(draw_dusk_cloud(
            &mut cv_high,
            DuskCloudSpec::new(1.5),
            (48.0, 48.0)
        ));
        assert_eq!(cv_high.into_frame().rgba, frames[3].rgba);
    }
}
