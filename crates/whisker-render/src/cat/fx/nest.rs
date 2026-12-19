//! 桌面「暖绒猫窝小基地」分层视觉原语（ID-57）：暖燕麦奶油针织外圈后壁、内凹软垫与前缘包裹弧边、小鱼骨织唛，支持空窝与猫蜷睡压陷态。

use std::f32::consts::TAU;

use tiny_skia::{PathBuilder, Transform};

use crate::canvas::{self, Canvas};

use super::super::rgba;

/// 桌面暖绒猫窝绘制参数（分后壁与前缘两层，自然包裹蜷睡猫身）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CozyNestStyle {
    /// 猫窝中心坐标（192×192 猫画布坐标，默认对齐脚底落点 `(96.0, 140.0)`）。
    pub center: (f32, f32),
    /// 猫窝外圈水平半轴（逻辑像素，默认 `66.0`）。
    pub radius_x: f32,
    /// 猫窝外圈垂直半轴（逻辑像素，默认 `22.0`）。
    pub radius_y: f32,
    /// 是否有猫蜷睡在窝内：`false` 为空窝轻盈微翘，`true` 为受压轻微拓宽压陷包裹。
    pub occupied: bool,
    /// 整体可见度倍率（`0.0..=1.0`，`<= 0.005` 时不绘制）。
    pub intensity: f32,
    /// 柔和呼吸相位（`0.0..=1.0`，猫蜷睡时为软垫增添微弱温润起伏）。
    pub breath_phase: f32,
}

impl Default for CozyNestStyle {
    fn default() -> Self {
        Self::new()
    }
}

impl CozyNestStyle {
    /// 构造默认暖燕麦奶油针织猫窝样式（空窝等待态）。
    pub const fn new() -> Self {
        Self {
            center: (96.0, 140.0),
            radius_x: 66.0,
            radius_y: 22.0,
            occupied: false,
            intensity: 1.0,
            breath_phase: 0.0,
        }
    }

    /// 切换空窝 / 猫蜷睡压陷状态。
    pub const fn with_occupied(mut self, occupied: bool) -> Self {
        self.occupied = occupied;
        self
    }

    /// 设置整体可见度倍率。
    pub const fn with_intensity(mut self, intensity: f32) -> Self {
        self.intensity = intensity;
        self
    }

    /// 设置猫窝中心坐标。
    pub const fn with_center(mut self, center: (f32, f32)) -> Self {
        self.center = center;
        self
    }

    /// 设置柔和呼吸相位。
    pub const fn with_breath(mut self, breath_phase: f32) -> Self {
        self.breath_phase = breath_phase;
        self
    }
}

struct NestGeom {
    cx: f32,
    cy: f32,
    rx: f32,
    ry: f32,
    alpha: f32,
    squish_y: f32,
}

fn resolve_geom(style: CozyNestStyle, origin: (f32, f32)) -> Option<NestGeom> {
    if !is_finite_pair(origin)
        || !is_finite_pair(style.center)
        || !style.radius_x.is_finite()
        || !style.radius_y.is_finite()
        || !style.intensity.is_finite()
        || !style.breath_phase.is_finite()
        || style.intensity <= 0.005
        || style.radius_x <= 12.0
        || style.radius_y <= 6.0
    {
        return None;
    }
    let alpha = style.intensity.clamp(0.0, 1.0);
    let breath = if style.occupied {
        (style.breath_phase.rem_euclid(1.0) * TAU).sin() * 0.8
    } else {
        0.0
    };
    let rx_scale = if style.occupied { 1.03 } else { 1.0 };
    let cx = style.center.0.clamp(52.0, 140.0);
    let cy = style.center.1.clamp(92.0, 152.0);
    let rx = (style.radius_x * rx_scale + breath * 0.4).clamp(32.0, 74.0);
    let ry = style.radius_y.clamp(12.0, 28.0);
    let squish_y = if style.occupied {
        2.6 + breath * 0.5
    } else {
        0.0
    };
    Some(NestGeom {
        cx,
        cy,
        rx,
        ry,
        alpha,
        squish_y,
    })
}

/// 绘制猫窝后层（画在猫身之下）：地面柔和接触影、暖燕麦外圈后壁、针织纹理与内凹焦糖软垫。
///
/// 任何关键浮点参数非有限或强度过低时安全返回 `false` 且不绘制。
pub fn draw_cozy_nest_back(cv: &mut Canvas, style: CozyNestStyle, origin: (f32, f32)) -> bool {
    let Some(g) = resolve_geom(style, origin) else {
        return false;
    };
    let t = Transform::from_translate(origin.0, origin.1);
    let a = |base: f32| (base * g.alpha) as u8;

    // 1. 底部柔和椭圆接触影（贴合浅/深桌面背景）
    if let Some(shadow) = canvas::oval(
        g.cx - g.rx * 1.05,
        g.cy + g.ry * 0.28,
        g.cx + g.rx * 1.05,
        g.cy + g.ry * 1.18,
    ) {
        cv.fill(&shadow, rgba(0x36_24_18, a(56.0)), t);
    }

    // 2. 暖燕麦外圈后壁（略抬高形成包裹靠背感）
    let back_top = g.cy - g.ry * 1.18 + g.squish_y * 0.45;
    let back_bot = g.cy + g.ry * 0.96;
    if let Some(outer) = canvas::oval(g.cx - g.rx, back_top, g.cx + g.rx, back_bot) {
        cv.fill(&outer, rgba(0xE8_D6_BE, a(255.0)), t);
        cv.stroke(&outer, rgba(0x6E_52_3D, a(235.0)), 2.2, t);
    }

    // 3. 后壁顶部奶油针织高光弧
    let mut hi = PathBuilder::new();
    hi.move_to(g.cx - g.rx * 0.68, g.cy - g.ry * 0.72 + g.squish_y * 0.35);
    hi.quad_to(
        g.cx,
        back_top + 2.2,
        g.cx + g.rx * 0.68,
        g.cy - g.ry * 0.72 + g.squish_y * 0.35,
    );
    if let Some(hp) = hi.finish() {
        cv.stroke(&hp, rgba(0xF8_F0_E3, a(195.0)), 3.2, t);
    }

    // 4. 内凹奶油焦糖软垫与内壁阴影（猫蜷睡时内阴影略加深，增强陷入感）
    let inner_rx = g.rx * 0.78;
    let inner_top = g.cy - g.ry * 0.62 + g.squish_y * 0.6;
    let inner_bot = g.cy + g.ry * 0.68;
    if let Some(cushion) = canvas::oval(g.cx - inner_rx, inner_top, g.cx + inner_rx, inner_bot) {
        cv.fill(&cushion, rgba(0xD3_B7_97, a(255.0)), t);
        let depth_a = if style.occupied { 92.0 } else { 58.0 };
        cv.stroke(&cushion, rgba(0x8C_6B_4E, a(depth_a)), 2.6, t);
    }
    if let Some(well) = canvas::oval(
        g.cx - inner_rx * 0.76,
        inner_top + 4.0,
        g.cx + inner_rx * 0.76,
        inner_bot - 3.0,
    ) {
        let well_a = if style.occupied { 78.0 } else { 42.0 };
        cv.fill(&well, rgba(0xB9_97_74, a(well_a)), t);
    }

    // 5. 后壁两侧柔和针织棱纹
    for side in [-1.0f32, 1.0] {
        for frac in [0.56f32, 0.76] {
            let x0 = g.cx + side * g.rx * frac;
            let y0 = g.cy - g.ry * 0.82 + g.squish_y * 0.3;
            let mut rib = PathBuilder::new();
            rib.move_to(x0, y0);
            rib.quad_to(x0 + side * 3.0, y0 + 5.5, x0 + side * 1.2, y0 + 10.0);
            if let Some(rp) = rib.finish() {
                cv.stroke(&rp, rgba(0xA6_88_6B, a(125.0)), 1.35, t);
            }
        }
    }

    true
}

/// 绘制猫窝前层（画在猫身之前、气泡之下）：前缘柔软护边弧唇、针织棱纹与右侧小鱼骨织唛。
///
/// 任何关键浮点参数非有限或强度过低时安全返回 `false` 且不绘制。
pub fn draw_cozy_nest_front(cv: &mut Canvas, style: CozyNestStyle, origin: (f32, f32)) -> bool {
    let Some(g) = resolve_geom(style, origin) else {
        return false;
    };
    let t = Transform::from_translate(origin.0, origin.1);
    let a = |base: f32| (base * g.alpha) as u8;

    // 1. 前缘柔软月牙护边（贴合底部弧线，猫蜷睡时中段轻压下沉形成包裹感）
    let rim_y = g.cy + g.ry * 0.14 + g.squish_y;
    let bot_y = g.cy + g.ry * 1.04;
    let mut lip = PathBuilder::new();
    lip.move_to(g.cx - g.rx * 0.99, g.cy + g.ry * 0.02);
    lip.quad_to(
        g.cx,
        rim_y + g.ry * 0.44,
        g.cx + g.rx * 0.99,
        g.cy + g.ry * 0.02,
    );
    lip.cubic_to(
        g.cx + g.rx * 0.94,
        bot_y,
        g.cx - g.rx * 0.94,
        bot_y,
        g.cx - g.rx * 0.99,
        g.cy + g.ry * 0.02,
    );
    lip.close();
    if let Some(lp) = lip.finish() {
        cv.fill(&lp, rgba(0xEC_DC_C6, a(255.0)), t);
        cv.stroke(&lp, rgba(0x6E_52_3D, a(235.0)), 2.1, t);
    }

    // 2. 前缘上沿奶油高光弧
    let mut crest = PathBuilder::new();
    crest.move_to(g.cx - g.rx * 0.80, g.cy + g.ry * 0.16 + g.squish_y * 0.4);
    crest.quad_to(
        g.cx,
        rim_y + g.ry * 0.46,
        g.cx + g.rx * 0.80,
        g.cy + g.ry * 0.16 + g.squish_y * 0.4,
    );
    if let Some(cp) = crest.finish() {
        cv.stroke(&cp, rgba(0xFA_F3_E8, a(185.0)), 2.2, t);
    }

    // 3. 前缘针织竖向棱纹（均匀 5 处，克制柔和）
    for frac in [-0.62f32, -0.32, 0.0, 0.30, 0.58] {
        let x = g.cx + g.rx * frac;
        let arch = 1.0 - frac * frac;
        let y0 = g.cy + g.ry * (0.24 + 0.24 * arch) + g.squish_y * arch * 0.85;
        let y1 = y0 + 6.5;
        let mut stitch = PathBuilder::new();
        stitch.move_to(x, y0);
        stitch.line_to(x - frac * 2.2, y1);
        if let Some(sp) = stitch.finish() {
            cv.stroke(&sp, rgba(0xAE_90_72, a(130.0)), 1.35, t);
        }
    }

    // 4. 右前侧小鱼骨布艺织唛（精致标识，不画文字）
    let tx = g.cx + g.rx * 0.44;
    let ty = g.cy + g.ry * 0.62 + g.squish_y * 0.35;
    let tag_t = Transform::from_rotate(-10.0)
        .post_translate(tx, ty)
        .post_concat(t);
    if let Some(tag) = rounded_box_path(-9.0, -4.6, 18.0, 9.2, 2.4) {
        cv.fill(&tag, rgba(0xF7_EE_DF, a(250.0)), tag_t);
        cv.stroke(&tag, rgba(0x6E_52_3D, a(220.0)), 1.3, tag_t);
    }
    let mut fish = PathBuilder::new();
    // 鱼骨主脊 + 两条小刺 + 小尾叉
    fish.move_to(-4.8, 0.0);
    fish.line_to(4.2, 0.0);
    fish.move_to(-1.2, -2.2);
    fish.line_to(-1.2, 2.2);
    fish.move_to(1.4, -2.0);
    fish.line_to(1.4, 2.0);
    fish.move_to(4.0, 0.0);
    fish.line_to(6.0, -2.0);
    fish.move_to(4.0, 0.0);
    fish.line_to(6.0, 2.0);
    if let Some(fp) = fish.finish() {
        cv.stroke(&fp, rgba(0xB4_76_48, a(235.0)), 1.2, tag_t);
    }
    if let Some(head) = PathBuilder::from_circle(-4.8, 0.0, 1.45) {
        cv.fill(&head, rgba(0xB4_76_48, a(235.0)), tag_t);
    }

    true
}

fn rounded_box_path(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<tiny_skia::Path> {
    let r = r.min(w * 0.5).min(h * 0.5);
    let (x1, y1) = (x + w, y + h);
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x1 - r, y);
    pb.quad_to(x1, y, x1, y + r);
    pb.line_to(x1, y1 - r);
    pb.quad_to(x1, y1, x1 - r, y1);
    pb.line_to(x + r, y1);
    pb.quad_to(x, y1, x, y1 - r);
    pb.line_to(x, y + r);
    pb.quad_to(x, y, x + r, y);
    pb.close();
    pb.finish()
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
    fn cozy_nest_guards_invalid_and_zero_intensity_inputs() {
        let mut cv = Canvas::new(192, 192, 1.0).unwrap();
        for bad in [
            CozyNestStyle::new().with_intensity(0.0),
            CozyNestStyle::new().with_intensity(f32::NAN),
            CozyNestStyle::new().with_center((f32::INFINITY, 140.0)),
            CozyNestStyle::new().with_breath(f32::NAN),
        ] {
            assert!(!draw_cozy_nest_back(&mut cv, bad, (0.0, 0.0)));
            assert!(!draw_cozy_nest_front(&mut cv, bad, (0.0, 0.0)));
        }
        assert_eq!(count_opaque(cv), 0);
    }

    #[test]
    fn cozy_nest_renders_unclipped_empty_and_occupied_states() {
        let mut empty_cv = Canvas::new(192, 192, 1.0).unwrap();
        let empty = CozyNestStyle::new().with_occupied(false);
        assert!(draw_cozy_nest_back(&mut empty_cv, empty, (0.0, 0.0)));
        assert!(draw_cozy_nest_front(&mut empty_cv, empty, (0.0, 0.0)));
        let fe = empty_cv.into_frame();
        assert!(!fe.diagnostics().empty && !fe.diagnostics().is_clipped);

        let mut occ_cv = Canvas::new(192, 192, 1.0).unwrap();
        let occ = CozyNestStyle::new().with_occupied(true).with_breath(0.25);
        assert!(draw_cozy_nest_back(&mut occ_cv, occ, (0.0, 0.0)));
        assert!(draw_cozy_nest_front(&mut occ_cv, occ, (0.0, 0.0)));
        let fo = occ_cv.into_frame();
        assert!(!fo.diagnostics().empty && !fo.diagnostics().is_clipped);
        assert_ne!(fe.rgba, fo.rgba, "空窝与猫蜷睡压陷态应有视觉差异");
    }
}
