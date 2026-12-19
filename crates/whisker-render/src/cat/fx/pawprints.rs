//! 桌面「踩踩肉垫印」半透明淡出微特效原语（ID-59）：2–3 枚错落小猫肉垫爪印（圆润掌垫 + 4 枚小趾垫），支持暖粉/暖棕配色与错拍渐隐。

use tiny_skia::{PathBuilder, Transform};

use crate::canvas::{self, Canvas};

use super::super::rgba;

/// 肉垫爪印配色方案（兼顾浅色与深色桌面壁纸的柔和辨识度）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PawprintPalette {
    /// 柔和暖粉肉垫（默认，轻盈萌系）。
    WarmPink,
    /// 柔和暖棕肉垫（呼应咖啡/木质桌面质感）。
    WarmBrown,
}

impl PawprintPalette {
    const fn colors(self) -> (u32, u32, u32) {
        match self {
            // (主填充色, 轻描边色, 奶油微高光色)
            PawprintPalette::WarmPink => (0xEB_98_A6, 0x9C_58_66, 0xFF_E6_EC),
            PawprintPalette::WarmBrown => (0xC0_8A_62, 0x72_4A_30, 0xF7_E2_CE),
        }
    }
}

/// 桌面「踩踩肉垫印」半透明淡出微特效绘制参数。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PawprintsStyle {
    /// 归一化淡出进度（`0.0..=1.0`，控制 2–3 枚爪印错拍显现与柔和渐隐）。
    pub progress: f32,
    /// 整体可见度倍率（`0.0..=1.0`，`<= 0.005` 时不绘制）。
    pub intensity: f32,
    /// 爪印轨迹中心锚点（192×192 猫画布坐标，默认居中 `(96.0, 108.0)`）。
    pub anchor: (f32, f32),
    /// 肉垫配色方案（默认暖粉）。
    pub palette: PawprintPalette,
    /// 绘制枚数（自动夹紧到 `2..=3`，默认 `3`）。
    pub count: u8,
}

impl PawprintsStyle {
    /// 构造默认暖粉 3 枚肉垫印样式。
    pub const fn new(progress: f32) -> Self {
        Self {
            progress,
            intensity: 0.88,
            anchor: (96.0, 108.0),
            palette: PawprintPalette::WarmPink,
            count: 3,
        }
    }

    /// 设置整体可见度倍率。
    pub const fn with_intensity(mut self, intensity: f32) -> Self {
        self.intensity = intensity;
        self
    }

    /// 设置轨迹中心锚点。
    pub const fn with_anchor(mut self, anchor: (f32, f32)) -> Self {
        self.anchor = anchor;
        self
    }

    /// 切换暖粉/暖棕配色方案。
    pub const fn with_palette(mut self, palette: PawprintPalette) -> Self {
        self.palette = palette;
        self
    }

    /// 设置爪印枚数（2 或 3 枚）。
    pub const fn with_count(mut self, count: u8) -> Self {
        self.count = count;
        self
    }
}

/// 在安全区内绘制 2–3 枚错落小猫肉垫爪印，按 `progress ∈ [0, 1]` 错拍柔和淡出。
///
/// 任何关键浮点参数非有限、进度越界或强度过低时安全返回 `false` 且不绘制。
pub fn draw_pawprints(cv: &mut Canvas, style: PawprintsStyle, origin: (f32, f32)) -> bool {
    if !is_finite_pair(origin)
        || !is_finite_pair(style.anchor)
        || !style.progress.is_finite()
        || !style.intensity.is_finite()
        || style.intensity <= 0.005
        || style.progress < 0.0
        || style.progress >= 1.0
    {
        return false;
    }

    let base_alpha = style.intensity.clamp(0.0, 1.0);
    let ax = style.anchor.0.clamp(56.0, 136.0);
    let ay = style.anchor.1.clamp(58.0, 140.0);
    let count = style.count.clamp(2, 3) as usize;
    let (fill_hex, rim_hex, hi_hex) = style.palette.colors();
    let base_t = Transform::from_translate(origin.0, origin.1);

    // 3 枚错落步态爪印（从左下向右上轻踩，带自然左右脚倾角与错拍起始时刻）
    let prints = [
        (-34.0f32, 22.0f32, -16.0f32, 0.94f32, 0.00f32),
        (2.0, -3.0, 12.0, 1.02, 0.14),
        (36.0, -26.0, -9.0, 0.96, 0.28),
    ];

    let mut drew_any = false;
    for &(dx, dy, angle_deg, scale, start) in prints.iter().take(count) {
        let fade = print_envelope(style.progress, start) * base_alpha;
        if fade <= 0.02 {
            continue;
        }
        let px = (ax + dx).clamp(26.0, 166.0);
        let py = (ay + dy).clamp(26.0, 166.0);
        let pt = Transform::from_scale(scale, scale)
            .post_rotate(angle_deg)
            .post_translate(px, py)
            .post_concat(base_t);
        draw_single_pawprint(cv, fill_hex, rim_hex, hi_hex, fade, pt);
        drew_any = true;
    }

    drew_any
}

/// 绘制单枚小猫肉垫：1 枚圆润三叶状大掌垫 + 4 枚弧形排列小趾垫 + 轻柔奶油高光点。
fn draw_single_pawprint(
    cv: &mut Canvas,
    fill_hex: u32,
    rim_hex: u32,
    hi_hex: u32,
    fade: f32,
    t: Transform,
) {
    let fill = rgba(fill_hex, (172.0 * fade) as u8);
    let rim = rgba(rim_hex, (128.0 * fade) as u8);
    let hi = rgba(hi_hex, (140.0 * fade) as u8);

    // 1. 圆润大掌垫（上圆下宽、底缘微凹的软萌肉垫轮廓）
    let mut palm = PathBuilder::new();
    palm.move_to(0.0, -5.8);
    palm.cubic_to(6.2, -5.8, 10.6, -0.6, 9.6, 5.2);
    palm.cubic_to(8.8, 9.4, 4.2, 10.4, 0.0, 8.6);
    palm.cubic_to(-4.2, 10.4, -8.8, 9.4, -9.6, 5.2);
    palm.cubic_to(-10.6, -0.6, -6.2, -5.8, 0.0, -5.8);
    palm.close();
    if let Some(p) = palm.finish() {
        cv.fill(&p, fill, t);
        cv.stroke(&p, rim, 1.35, t);
    }
    if let Some(shine) = canvas::oval(-3.6, -2.6, 1.8, 1.2) {
        cv.fill(&shine, hi, t);
    }

    // 2. 4 枚弧形排列小趾垫（外侧略斜、内侧偏高）
    let toes = [
        (-10.8f32, -8.4f32, -24.0f32, 3.1f32, 4.2f32),
        (-3.9, -13.4, -8.0, 3.3, 4.5),
        (3.9, -13.4, 8.0, 3.3, 4.5),
        (10.8, -8.4, 24.0, 3.1, 4.2),
    ];
    for (tx, ty, rot, rx, ry) in toes {
        let tt = Transform::from_rotate(rot)
            .post_translate(tx, ty)
            .post_concat(t);
        if let Some(toe) = canvas::oval(-rx, -ry, rx, ry) {
            cv.fill(&toe, fill, tt);
            cv.stroke(&toe, rim, 1.15, tt);
        }
        if let Some(dot) = canvas::oval(-rx * 0.45, -ry * 0.55, rx * 0.25, -ry * 0.05) {
            cv.fill(&dot, hi, tt);
        }
    }
}

/// 单枚爪印的错拍显现与柔和淡出包络曲线。
fn print_envelope(progress: f32, start: f32) -> f32 {
    if progress <= start {
        return 0.0;
    }
    let span = (1.0 - start).max(0.2);
    let u = ((progress - start) / span).clamp(0.0, 1.0);
    if u < 0.16 {
        u / 0.16
    } else if u > 0.48 {
        ((1.0 - u) / 0.52).clamp(0.0, 1.0)
    } else {
        1.0
    }
}

fn is_finite_pair((x, y): (f32, f32)) -> bool {
    x.is_finite() && y.is_finite()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn count_opaque(cv: Canvas) -> usize {
        cv.into_frame()
            .rgba
            .chunks_exact(4)
            .filter(|px| px[3] > 0)
            .count()
    }

    #[test]
    fn pawprints_guard_invalid_and_silent_inputs() {
        let mut cv = Canvas::new(192, 192, 1.0).unwrap();
        for bad in [
            PawprintsStyle::new(f32::NAN),
            PawprintsStyle::new(f32::INFINITY),
            PawprintsStyle::new(-0.1),
            PawprintsStyle::new(1.0),
            PawprintsStyle::new(0.4).with_intensity(0.0),
            PawprintsStyle::new(0.4).with_anchor((f32::NAN, 96.0)),
        ] {
            assert!(!draw_pawprints(&mut cv, bad, (0.0, 0.0)));
        }
        assert_eq!(count_opaque(cv), 0);
    }

    #[test]
    fn pawprints_render_unclipped_staggered_fade_and_both_palettes() {
        let mut early = Canvas::new(192, 192, 1.0).unwrap();
        let mut mid = Canvas::new(192, 192, 1.0).unwrap();
        let mut brown = Canvas::new(192, 192, 1.0).unwrap();

        assert!(draw_pawprints(
            &mut early,
            PawprintsStyle::new(0.20),
            (0.0, 0.0),
        ));
        assert!(draw_pawprints(
            &mut mid,
            PawprintsStyle::new(0.48),
            (0.0, 0.0),
        ));
        assert!(draw_pawprints(
            &mut brown,
            PawprintsStyle::new(0.48)
                .with_palette(PawprintPalette::WarmBrown)
                .with_count(2),
            (0.0, 0.0),
        ));

        let fe = early.into_frame();
        let fm = mid.into_frame();
        let fb = brown.into_frame();
        for f in [&fe, &fm, &fb] {
            let d = f.diagnostics();
            assert!(!d.empty && !d.is_clipped, "肉垫爪印应可见且零裁切");
        }
        assert_ne!(fe.rgba, fm.rgba, "不同淡出进度应呈错拍变化");
        assert_ne!(fm.rgba, fb.rgba, "暖粉与暖棕配色应有明显差异");
    }
}
