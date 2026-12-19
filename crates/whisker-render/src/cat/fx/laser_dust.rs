//! 激光红点光晕拖尾与扑击落地尘土的纯净矢量渲染原语（带防 NaN 守卫与离线单测）。

use tiny_skia::{PathBuilder, Transform};

use crate::canvas::{self, Canvas};

use super::super::rgba;

/// 激光红点渲染参数：逻辑坐标、可选拖尾起点、强度与内核半径。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LaserDotStyle {
    /// 红点当前逻辑坐标。
    pub pos: (f32, f32),
    /// 可选拖尾起点坐标（提供时绘制锥形渐隐拖尾线段）。
    pub trail_from: Option<(f32, f32)>,
    /// 整体可见度（`0.0..=1.0`，`<= 0.005` 时不绘制）。
    pub intensity: f32,
    /// 红点内核逻辑半径（默认 `3.2`）。
    pub radius: f32,
}

impl LaserDotStyle {
    /// 按给定坐标构造默认亮红激光点样式。
    pub const fn new(pos: (f32, f32)) -> Self {
        Self {
            pos,
            trail_from: None,
            intensity: 1.0,
            radius: 3.2,
        }
    }

    /// 附加拖尾起点坐标。
    pub const fn with_trail(mut self, from: (f32, f32)) -> Self {
        self.trail_from = Some(from);
        self
    }
}

/// 扑击落地尘土渲染参数：落点中心、扩散进度、整体强度与横向扩散半径。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PounceDustStyle {
    /// 落地接触点逻辑中心。
    pub center: (f32, f32),
    /// 扩散与淡出进度（`0.0` 刚落地 → `1.0` 消散完毕）。
    pub progress: f32,
    /// 整体强度倍率（`0.0..=1.0`）。
    pub intensity: f32,
    /// 单侧最大横向扩散距离（逻辑像素，默认 `26.0`）。
    pub spread: f32,
}

impl PounceDustStyle {
    /// 按落点与进度构造默认克制软绵尘土样式。
    pub const fn new(center: (f32, f32), progress: f32) -> Self {
        Self {
            center,
            progress,
            intensity: 1.0,
            spread: 26.0,
        }
    }
}

/// 绘制激光红点：高对比亮红内核 + 三层柔和径向光晕 + 可选锥形渐隐拖尾线段。
///
/// 任何关键浮点参数为非有限值、强度过低或半径非正时安全返回 `false` 且不绘制。
pub fn draw_laser_dot(cv: &mut Canvas, style: LaserDotStyle, origin: (f32, f32)) -> bool {
    if !is_finite_pair(style.pos)
        || !is_finite_pair(origin)
        || !style.intensity.is_finite()
        || !style.radius.is_finite()
        || style.intensity <= 0.005
        || style.radius <= 0.05
    {
        return false;
    }
    let t = Transform::from_translate(origin.0, origin.1);
    let a = style.intensity.clamp(0.0, 1.0);
    let r = style.radius.clamp(0.8, 18.0);
    let (px, py) = style.pos;

    // 1. 可选锥形渐隐拖尾：三层平滑嵌套锥形多边形（丝滑无分段串珠感）
    if let Some((fx, fy)) = style.trail_from
        && is_finite_pair((fx, fy))
    {
        let dx = px - fx;
        let dy = py - fy;
        let len = (dx * dx + dy * dy).sqrt();
        if len >= 0.5 {
            let nx = -dy / len;
            let ny = dx / len;
            // 外层淡红宽锥、中层暖红锥、内层近端高光短锥，自然模拟激光高速移动残影
            for (start_t, half_w, hex, alpha) in [
                (0.0, r * 1.85, 0xFF_32_42, 48.0),
                (0.24, r * 1.12, 0xFF_42_50, 92.0),
                (0.52, r * 0.58, 0xFF_7A_82, 145.0),
            ] {
                let sx = fx + dx * start_t;
                let sy = fy + dy * start_t;
                let mut cone = PathBuilder::new();
                cone.move_to(sx, sy);
                cone.line_to(px + nx * half_w, py + ny * half_w);
                cone.line_to(px - nx * half_w, py - ny * half_w);
                cone.close();
                if let Some(path) = cone.finish() {
                    cv.fill(&path, rgba(hex, (alpha * a) as u8), t);
                }
            }
        }
    }

    // 2. 三层柔和径向光晕（外晕 → 中晕 → 炽红内晕）
    for (mult, hex, alpha) in [
        (3.1, 0xFF_24_36, 46.0),
        (2.05, 0xFF_30_40, 96.0),
        (1.35, 0xFF_3B_48, 155.0),
    ] {
        if let Some(halo) = PathBuilder::from_circle(px, py, r * mult) {
            cv.fill(&halo, rgba(hex, (alpha * a) as u8), t);
        }
    }

    // 3. 高对比亮红内核 + 中心微白灼亮点
    if let Some(core) = PathBuilder::from_circle(px, py, r) {
        cv.fill(&core, rgba(0xFF_1E_30, (250.0 * a) as u8), t);
    }
    if let Some(hot) = PathBuilder::from_circle(px - r * 0.16, py - r * 0.16, (r * 0.44).max(0.7)) {
        cv.fill(&hot, rgba(0xFF_EC_EE, (235.0 * a) as u8), t);
    }
    true
}

/// 绘制扑击落地尘土：落地瞬间向两侧散开的克制软绵小尘土团（随进度淡出扩散，不抢猫身主体）。
///
/// 任何关键浮点参数为非有限值、进度已结束（`>= 1.0`）或强度过低时安全返回 `false`。
pub fn draw_pounce_dust(cv: &mut Canvas, style: PounceDustStyle, origin: (f32, f32)) -> bool {
    if !is_finite_pair(style.center)
        || !is_finite_pair(origin)
        || !style.progress.is_finite()
        || !style.intensity.is_finite()
        || !style.spread.is_finite()
        || style.intensity <= 0.005
        || style.spread <= 0.5
        || style.progress < 0.0
        || style.progress >= 1.0
    {
        return false;
    }
    let t = Transform::from_translate(origin.0, origin.1);
    let p = style.progress.clamp(0.0, 1.0);
    let ease = 1.0 - (1.0 - p) * (1.0 - p);
    let fade = (1.0 - p).powf(1.35) * style.intensity.clamp(0.0, 1.0);
    if fade <= 0.005 {
        return false;
    }
    let spread = style.spread.clamp(4.0, 96.0);
    let (cx0, cy0) = style.center;
    let fill_a = (fade * 190.0) as u8;
    let rim_a = (fade * 115.0) as u8;
    let hi_a = (fade * 135.0) as u8;

    // 两侧对称散开的 3 团克制软绵尘土 + 1 颗微尘点
    for side in [-1.0f32, 1.0] {
        for (reach_k, base_r, lift_k) in [(0.42, 5.6, 0.30), (0.76, 4.3, 0.62), (1.06, 3.0, 0.45)] {
            let dist = spread * (0.28 + reach_k * (0.35 + 0.65 * ease));
            let px = cx0 + side * dist;
            let py = cy0 - lift_k * (4.0 + 7.5 * ease);
            let rx = base_r * (1.12 + 0.36 * ease);
            let ry = base_r * (0.76 + 0.24 * ease);
            if let Some(puff) = canvas::oval(px - rx, py - ry, px + rx, py + ry) {
                cv.fill(&puff, rgba(0xF3_E8_D8, fill_a), t);
                cv.stroke(&puff, rgba(0xA6_90_78, rim_a), 1.15, t);
            }
            if let Some(hi) = canvas::oval(
                px - rx * 0.45,
                py - ry * 0.55,
                px + rx * 0.25,
                py - ry * 0.05,
            ) {
                cv.fill(&hi, rgba(0xFF_FB_F4, hi_a), t);
            }
        }
        // 外侧轻盈小微尘圆点
        let mote_x = cx0 + side * spread * (0.95 + 0.48 * ease);
        let mote_y = cy0 - 7.0 - 6.0 * ease;
        if let Some(mote) = PathBuilder::from_circle(mote_x, mote_y, 1.6 * (1.0 - 0.35 * ease)) {
            cv.fill(&mote, rgba(0xEB_DC_C6, fill_a), t);
        }
    }
    true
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
    fn laser_dot_renders_with_and_without_trail_and_guards_invalid_inputs() {
        let mut cv_invalid = Canvas::new(64, 64, 1.0).unwrap();
        assert!(!draw_laser_dot(
            &mut cv_invalid,
            LaserDotStyle::new((f32::NAN, 20.0)),
            (0.0, 0.0),
        ));
        assert!(!draw_laser_dot(
            &mut cv_invalid,
            LaserDotStyle {
                intensity: 0.0,
                ..LaserDotStyle::new((20.0, 20.0))
            },
            (0.0, 0.0),
        ));
        assert_eq!(count_opaque(cv_invalid), 0);

        let mut cv_dot = Canvas::new(64, 64, 1.0).unwrap();
        assert!(draw_laser_dot(
            &mut cv_dot,
            LaserDotStyle::new((32.0, 32.0)),
            (0.0, 0.0),
        ));
        let dot_px = count_opaque(cv_dot);

        let mut cv_trail = Canvas::new(64, 64, 1.0).unwrap();
        assert!(draw_laser_dot(
            &mut cv_trail,
            LaserDotStyle::new((44.0, 28.0)).with_trail((12.0, 40.0)),
            (0.0, 0.0),
        ));
        let trail_px = count_opaque(cv_trail);

        assert!(dot_px > 20, "激光红点应画出明显光晕与内核，实际 {dot_px}");
        assert!(
            trail_px > dot_px,
            "带锥形拖尾的像素覆盖（{trail_px}）应多于单点（{dot_px}）"
        );
    }

    #[test]
    fn pounce_dust_spreads_fades_and_guards_invalid_inputs() {
        let mut cv_bad = Canvas::new(96, 64, 1.0).unwrap();
        assert!(!draw_pounce_dust(
            &mut cv_bad,
            PounceDustStyle::new((f32::INFINITY, 40.0), 0.2),
            (0.0, 0.0),
        ));
        assert!(!draw_pounce_dust(
            &mut cv_bad,
            PounceDustStyle::new((48.0, 40.0), 1.0),
            (0.0, 0.0),
        ));
        assert!(!draw_pounce_dust(
            &mut cv_bad,
            PounceDustStyle::new((48.0, 40.0), -0.1),
            (0.0, 0.0),
        ));
        assert_eq!(count_opaque(cv_bad), 0);

        let mut cv_early = Canvas::new(128, 64, 1.0).unwrap();
        assert!(draw_pounce_dust(
            &mut cv_early,
            PounceDustStyle::new((64.0, 44.0), 0.15),
            (0.0, 0.0),
        ));
        let early_frame = cv_early.into_frame();

        let mut cv_late = Canvas::new(128, 64, 1.0).unwrap();
        assert!(draw_pounce_dust(
            &mut cv_late,
            PounceDustStyle::new((64.0, 44.0), 0.80),
            (0.0, 0.0),
        ));
        let late_frame = cv_late.into_frame();

        let max_alpha =
            |f: &crate::frame::Frame| f.rgba.chunks_exact(4).map(|p| p[3]).max().unwrap_or(0);
        assert!(max_alpha(&early_frame) > max_alpha(&late_frame));
        assert!(max_alpha(&early_frame) > 80);
    }
}
