//! 桌面绿植盆栽五阶段成长视觉原语（ID-79）：暖陶圆盆、深色花土、猫草嫩叶至盛开小花及浇水微光水珠。

use std::f32::consts::TAU;

use tiny_skia::{Color, PathBuilder, Transform};

use crate::canvas::{self, Canvas};

/// 盆栽相对猫画布中心基准点的水平最大安全偏移。
const MAX_OFFSET_X: f32 = 62.0;
/// 盆栽相对猫画布基准点的垂直安全偏移范围。
const MIN_OFFSET_Y: f32 = -22.0;
const MAX_OFFSET_Y: f32 = 12.0;
/// `192×192` 猫画布内盆栽默认基准中心点（位于桌面地面高度）。
const BASE_CENTER: (f32, f32) = (96.0, 148.0);
/// 盆栽中心安全夹紧区间，确保 1x/2x 下花盆、叶片与花朵均不发生边缘裁切。
const SAFE_CX_RANGE: (f32, f32) = (30.0, 162.0);
const SAFE_CY_RANGE: (f32, f32) = (126.0, 162.0);

/// 桌面绿植盆栽的五阶段成长视觉等级。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeskPlantVisualStage {
    /// 阶段 1：破土幼苗（两片嫩绿小芽）。
    Seedling,
    /// 阶段 2：抽芽小草（三片细长弯曲嫩叶）。
    Sprout,
    /// 阶段 3：葱郁猫草（五片错落舒展叶片）。
    Leafy,
    /// 阶段 4：含苞待放（葱郁叶片与两支淡黄花苞）。
    Budding,
    /// 阶段 5：盛开小花（葱郁叶片与三朵洁白暖芯小花）。
    Blooming,
}

/// 整窗场景内叠加的桌面绿植盆栽渲染参数（坐标相对 `192×192` 猫画布基准点）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DeskPlantOverlay {
    /// 当前五阶段成长形态。
    pub stage: DeskPlantVisualStage,
    /// 盆栽相对基准中心点的逻辑偏移（像素）。
    pub offset_px: (f32, f32),
    /// 叶片微风轻摇相位 `0.0..=1.0`。
    pub sway_phase: f32,
    /// 刚浇水后的清透水珠微光强度 `0.0..=1.0`（`<= 0.005` 时不绘制水珠）。
    pub watered_pulse: f32,
}

impl DeskPlantOverlay {
    /// 构造默认静态、未浇水态的桌面绿植叠加参数。
    pub const fn new(stage: DeskPlantVisualStage, offset_px: (f32, f32)) -> Self {
        Self {
            stage,
            offset_px,
            sway_phase: 0.0,
            watered_pulse: 0.0,
        }
    }

    /// 设置叶片微风轻摇相位（自动循环归一化至 `0.0..=1.0`）。
    pub const fn with_sway(mut self, sway_phase: f32) -> Self {
        self.sway_phase = sway_phase;
        self
    }

    /// 设置浇水微光水珠脉冲强度（`0.0..=1.0`）。
    pub const fn with_watered_pulse(mut self, watered_pulse: f32) -> Self {
        self.watered_pulse = watered_pulse;
        self
    }
}

/// 在 `cv` 上按 `origin`（通常为 `(0.0, CAT_TOP)`）绘制桌面绿植盆栽。
/// 若参数包含非有限值（NaN/Infinity）则跳过绘制并返回 `false`。
pub fn draw_desk_plant(cv: &mut Canvas, overlay: DeskPlantOverlay, origin: (f32, f32)) -> bool {
    if !overlay.offset_px.0.is_finite()
        || !overlay.offset_px.1.is_finite()
        || !overlay.sway_phase.is_finite()
        || !overlay.watered_pulse.is_finite()
        || !origin.0.is_finite()
        || !origin.1.is_finite()
    {
        return false;
    }

    let dx = overlay.offset_px.0.clamp(-MAX_OFFSET_X, MAX_OFFSET_X);
    let dy = overlay.offset_px.1.clamp(MIN_OFFSET_Y, MAX_OFFSET_Y);
    let cx = (BASE_CENTER.0 + dx).clamp(SAFE_CX_RANGE.0, SAFE_CX_RANGE.1);
    let cy = (BASE_CENTER.1 + dy).clamp(SAFE_CY_RANGE.0, SAFE_CY_RANGE.1);
    let sway = (overlay.sway_phase.rem_euclid(1.0) * TAU).sin() * 2.1;
    let pulse = overlay.watered_pulse.clamp(0.0, 1.0);
    let t = Transform::from_translate(origin.0, origin.1);

    draw_ground_shadow(cv, cx, cy, t);
    draw_terracotta_pot(cv, cx, cy, t);
    draw_soil(cv, cx, cy, t);
    draw_foliage(cv, cx, cy - 5.4, overlay.stage, sway, t);
    if pulse > 0.005 {
        draw_water_droplets(cv, cx, cy - 5.4, overlay.stage, sway, pulse, t);
    }
    true
}

fn rgba(hex: u32, alpha: f32) -> Color {
    let r = ((hex >> 16) & 0xFF) as u8;
    let g = ((hex >> 8) & 0xFF) as u8;
    let b = (hex & 0xFF) as u8;
    let a = (alpha.clamp(0.0, 1.0) * 255.0).round() as u8;
    Color::from_rgba8(r, g, b, a)
}

fn ellipse(cx: f32, cy: f32, rx: f32, ry: f32) -> Option<tiny_skia::Path> {
    canvas::oval(cx - rx, cy - ry, cx + rx, cy + ry)
}

fn draw_ground_shadow(cv: &mut Canvas, cx: f32, cy: f32, t: Transform) {
    if let Some(outer) = ellipse(cx, cy + 16.4, 17.5, 4.0) {
        cv.fill(&outer, rgba(0x3E_34_2E, 0.14), t);
    }
    if let Some(inner) = ellipse(cx, cy + 16.2, 12.6, 2.7) {
        cv.fill(&inner, rgba(0x32_28_22, 0.14), t);
    }
}

fn draw_terracotta_pot(cv: &mut Canvas, cx: f32, cy: f32, t: Transform) {
    let outline = rgba(0x5E_3C_2B, 0.94);

    // 暖陶盆身：上宽下收的圆润梯形轮廓
    let mut body = PathBuilder::new();
    body.move_to(cx - 13.6, cy - 2.0);
    body.line_to(cx - 10.2, cy + 13.8);
    body.cubic_to(cx - 9.4, cy + 16.4, cx - 5.2, cy + 17.2, cx, cy + 17.2);
    body.cubic_to(
        cx + 5.2,
        cy + 17.2,
        cx + 9.4,
        cy + 16.4,
        cx + 10.2,
        cy + 13.8,
    );
    body.line_to(cx + 13.6, cy - 2.0);
    body.close();
    if let Some(body_path) = body.finish() {
        cv.fill(&body_path, rgba(0xDB_7E_58, 0.98), t);
        cv.clipped(&body_path, t, |sub| {
            // 右侧柔暗面与盆沿下方投射阴影
            if let Some(shade) = ellipse(cx + 7.2, cy + 8.5, 11.5, 13.5) {
                sub.fill(&shade, rgba(0xBE_61_3F, 0.56), Transform::identity());
            }
            if let Some(rim_shadow) = ellipse(cx, cy - 1.5, 15.0, 3.2) {
                sub.fill(&rim_shadow, rgba(0xA4_4E_30, 0.44), Transform::identity());
            }
            // 左侧陶釉柔高光条
            if let Some(glaze) = ellipse(cx - 7.4, cy + 7.0, 2.6, 7.2) {
                sub.fill(
                    &glaze,
                    rgba(0xF3_B1_91, 0.56),
                    canvas::rotate_about((cx - 7.4, cy + 7.0), -8.0),
                );
            }
        });
        cv.stroke(&body_path, outline, 1.55, t);
    }

    // 盆口圆润翻边
    let mut rim = PathBuilder::new();
    rim.move_to(cx - 15.6, cy - 6.8);
    rim.cubic_to(
        cx - 16.4,
        cy - 6.8,
        cx - 16.4,
        cy - 1.2,
        cx - 14.8,
        cy - 1.2,
    );
    rim.line_to(cx + 14.8, cy - 1.2);
    rim.cubic_to(
        cx + 16.4,
        cy - 1.2,
        cx + 16.4,
        cy - 6.8,
        cx + 15.6,
        cy - 6.8,
    );
    rim.close();
    if let Some(rim_path) = rim.finish() {
        cv.fill(&rim_path, rgba(0xE68B64, 0.99), t);
        cv.clipped(&rim_path, t, |sub| {
            if let Some(hi) = ellipse(cx - 6.5, cy - 5.0, 7.2, 1.4) {
                sub.fill(&hi, rgba(0xF7_C2_A7, 0.58), Transform::identity());
            }
            if let Some(lo) = ellipse(cx + 8.0, cy - 2.6, 8.8, 2.6) {
                sub.fill(&lo, rgba(0xC2_65_43, 0.42), Transform::identity());
            }
        });
        cv.stroke(&rim_path, outline, 1.5, t);
    }
}

fn draw_soil(cv: &mut Canvas, cx: f32, cy: f32, t: Transform) {
    if let Some(soil) = ellipse(cx, cy - 6.2, 12.6, 3.0) {
        cv.fill(&soil, rgba(0x5C_3F_30, 0.98), t);
        cv.stroke(&soil, rgba(0x47_2F_22, 0.85), 0.9, t);
    }
    for (dx, dy, r) in [(-5.4, -6.2, 1.25), (3.8, -5.6, 1.1), (-0.8, -5.2, 1.0)] {
        if let Some(crumb) = PathBuilder::from_circle(cx + dx, cy + dy, r) {
            cv.fill(&crumb, rgba(0x7A_57_44, 0.72), t);
        }
    }
}

fn draw_foliage(
    cv: &mut Canvas,
    cx: f32,
    soil_y: f32,
    stage: DeskPlantVisualStage,
    sway: f32,
    t: Transform,
) {
    match stage {
        DeskPlantVisualStage::Seedling => {
            draw_stem(cv, (cx, soil_y), (cx + sway * 0.25, soil_y - 7.5), 1.5, t);
            draw_seed_leaf(cv, cx - 0.5 + sway * 0.2, soil_y - 7.0, -34.0, 5.4, 2.7, t);
            draw_seed_leaf(cv, cx + 0.5 + sway * 0.2, soil_y - 7.2, 30.0, 5.0, 2.5, t);
        }
        DeskPlantVisualStage::Sprout => {
            draw_blade(
                cv,
                (cx - 3.0, soil_y),
                (cx - 11.5 + sway * 0.6, soil_y - 16.5),
                (-11.0, -7.0),
                3.0,
                0x6C_B6_4B,
                t,
            );
            draw_blade(
                cv,
                (cx + 2.8, soil_y),
                (cx + 10.5 + sway * 0.7, soil_y - 15.0),
                (10.0, -6.5),
                2.8,
                0x7D_C5_57,
                t,
            );
            draw_blade(
                cv,
                (cx, soil_y),
                (cx + 1.4 + sway * 0.85, soil_y - 20.5),
                (-2.5, -10.0),
                3.2,
                0x93D364,
                t,
            );
        }
        DeskPlantVisualStage::Leafy
        | DeskPlantVisualStage::Budding
        | DeskPlantVisualStage::Blooming => {
            // 后排深绿叶片，营造层次与茂盛感
            draw_blade(
                cv,
                (cx - 4.5, soil_y),
                (cx - 16.5 + sway * 0.7, soil_y - 21.0),
                (-15.0, -10.5),
                3.5,
                0x56_9E_42,
                t,
            );
            draw_blade(
                cv,
                (cx + 4.5, soil_y),
                (cx + 16.2 + sway * 0.75, soil_y - 20.0),
                (15.0, -10.0),
                3.4,
                0x5E_A8_46,
                t,
            );

            // 中排与前排嫩绿猫草叶片
            draw_blade(
                cv,
                (cx - 1.8, soil_y),
                (cx - 9.2 + sway * 0.9, soil_y - 26.5),
                (-10.0, -14.0),
                3.8,
                0x7B_C6_54,
                t,
            );
            draw_blade(
                cv,
                (cx + 1.8, soil_y),
                (cx + 10.0 + sway * 0.9, soil_y - 25.5),
                (10.5, -13.5),
                3.7,
                0x86_CE_5D,
                t,
            );
            draw_blade(
                cv,
                (cx, soil_y + 0.4),
                (cx + 0.8 + sway, soil_y - 29.0),
                (-3.0, -15.5),
                3.9,
                0x99_D8_6A,
                t,
            );

            if matches!(stage, DeskPlantVisualStage::Budding) {
                draw_bud_stalk(
                    cv,
                    cx - 2.6,
                    soil_y,
                    cx - 8.5 + sway * 1.1,
                    soil_y - 31.0,
                    t,
                );
                draw_bud_stalk(
                    cv,
                    cx + 2.4,
                    soil_y,
                    cx + 7.8 + sway * 1.1,
                    soil_y - 29.0,
                    t,
                );
            } else if matches!(stage, DeskPlantVisualStage::Blooming) {
                draw_blossom_stalk(
                    cv,
                    cx - 2.8,
                    soil_y,
                    cx - 10.0 + sway * 1.15,
                    soil_y - 31.5,
                    4.1,
                    t,
                );
                draw_blossom_stalk(
                    cv,
                    cx + 3.0,
                    soil_y,
                    cx + 10.6 + sway * 1.1,
                    soil_y - 29.5,
                    3.7,
                    t,
                );
                draw_blossom_stalk(
                    cv,
                    cx + 0.2,
                    soil_y,
                    cx + 0.6 + sway * 1.2,
                    soil_y - 36.0,
                    4.6,
                    t,
                );
            }
        }
    }
}

fn draw_stem(cv: &mut Canvas, from: (f32, f32), to: (f32, f32), width: f32, t: Transform) {
    let mut pb = PathBuilder::new();
    pb.move_to(from.0, from.1);
    pb.quad_to(
        (from.0 + to.0) * 0.5 - 1.2,
        (from.1 + to.1) * 0.5,
        to.0,
        to.1,
    );
    if let Some(path) = pb.finish() {
        cv.stroke(&path, rgba(0x4F_8F_3B, 0.96), width, t);
    }
}

fn draw_seed_leaf(
    cv: &mut Canvas,
    pivot_x: f32,
    pivot_y: f32,
    angle_deg: f32,
    rx: f32,
    ry: f32,
    t: Transform,
) {
    let cx = pivot_x
        + if angle_deg < 0.0 {
            -rx * 0.85
        } else {
            rx * 0.85
        };
    let cy = pivot_y - ry * 0.35;
    let rot = canvas::rotate_about((pivot_x, pivot_y), angle_deg).post_concat(t);
    if let Some(leaf) = ellipse(cx, cy, rx, ry) {
        cv.outlined(
            &leaf,
            rgba(0x98_D4_62, 0.98),
            rgba(0x3F_6E_34, 0.92),
            1.15,
            rot,
        );
    }
}

fn draw_blade(
    cv: &mut Canvas,
    base: (f32, f32),
    tip: (f32, f32),
    ctrl_offset: (f32, f32),
    half_w: f32,
    fill_hex: u32,
    t: Transform,
) {
    let c1x = base.0 + ctrl_offset.0 * 0.55 - half_w * 0.5;
    let c1y = base.1 + ctrl_offset.1;
    let c2x = base.0 + ctrl_offset.0 * 0.55 + half_w * 0.7;
    let c2y = base.1 + ctrl_offset.1 + 1.5;

    let mut pb = PathBuilder::new();
    pb.move_to(base.0 - half_w * 0.55, base.1);
    pb.quad_to(c1x, c1y, tip.0, tip.1);
    pb.quad_to(c2x, c2y, base.0 + half_w * 0.55, base.1);
    pb.close();

    if let Some(path) = pb.finish() {
        cv.outlined(&path, rgba(fill_hex, 0.98), rgba(0x3C6B32, 0.92), 1.15, t);
    }
}

fn draw_bud_stalk(cv: &mut Canvas, bx: f32, by: f32, tx: f32, ty: f32, t: Transform) {
    draw_stem(cv, (bx, by), (tx, ty + 2.5), 1.35, t);
    if let Some(bud) = ellipse(tx, ty, 3.0, 4.1) {
        cv.outlined(&bud, rgba(0xFF_EE_A2, 0.98), rgba(0x6C5A32, 0.88), 1.0, t);
    }
    if let Some(sepal) = ellipse(tx, ty + 2.6, 2.7, 1.5) {
        cv.fill(&sepal, rgba(0x5F_A4_44, 0.96), t);
    }
}

fn draw_blossom_stalk(
    cv: &mut Canvas,
    bx: f32,
    by: f32,
    tx: f32,
    ty: f32,
    petal_r: f32,
    t: Transform,
) {
    draw_stem(cv, (bx, by), (tx, ty + petal_r * 0.4), 1.35, t);
    let outline = rgba(0x7D_65_44, 0.82);
    let offset = petal_r * 0.82;
    let r = petal_r * 0.62;
    for i in 0..5 {
        let angle = (i as f32) * (TAU / 5.0) - 0.35;
        let px = tx + offset * angle.cos();
        let py = ty + offset * angle.sin();
        if let Some(petal) = PathBuilder::from_circle(px, py, r) {
            cv.outlined(&petal, rgba(0xFF_FD_F5, 0.99), outline, 0.85, t);
        }
    }
    if let Some(core) = PathBuilder::from_circle(tx, ty, petal_r * 0.50) {
        cv.outlined(
            &core,
            rgba(0xF9_C7_4B, 0.99),
            rgba(0x8C_62_22, 0.85),
            0.75,
            t,
        );
    }
}

fn draw_water_droplets(
    cv: &mut Canvas,
    cx: f32,
    soil_y: f32,
    stage: DeskPlantVisualStage,
    sway: f32,
    pulse: f32,
    t: Transform,
) {
    let height_bias = match stage {
        DeskPlantVisualStage::Seedling => 10.0,
        DeskPlantVisualStage::Sprout => 17.0,
        DeskPlantVisualStage::Leafy => 23.0,
        DeskPlantVisualStage::Budding => 27.0,
        DeskPlantVisualStage::Blooming => 31.0,
    };
    let droplets: [(f32, f32, f32); 3] = [
        (-13.5, -(height_bias * 0.68), 2.35),
        (13.8, -(height_bias * 0.82), 2.10),
        (4.5, -(height_bias + 5.0), 1.85),
    ];
    for (dx, dy, r) in droplets {
        let x = cx + dx + sway * 0.55;
        let y = soil_y + dy - 1.5 * pulse;
        let rad = r * (0.82 + 0.18 * pulse);
        // 柔和外圈水光晕 + 晶莹水珠本体 + 高光点
        if let Some(halo) = PathBuilder::from_circle(x, y, rad * 1.55) {
            cv.fill(&halo, rgba(0xC2_F0_FF, 0.28 * pulse), t);
        }
        if let Some(drop) = PathBuilder::from_circle(x, y, rad) {
            cv.outlined(
                &drop,
                rgba(0xB4_EA_FD, 0.90 * pulse),
                rgba(0x52_9B_BA, 0.78 * pulse),
                0.75,
                t,
            );
        }
        if let Some(glint) =
            PathBuilder::from_circle(x - rad * 0.28, y - rad * 0.28, (rad * 0.36).max(0.45))
        {
            cv.fill(&glint, rgba(0xFF_FF_FF, 0.92 * pulse), t);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn count_opaque(rgba: &[u8]) -> usize {
        rgba.chunks_exact(4).filter(|px| px[3] > 0).count()
    }

    #[test]
    fn guards_non_finite_inputs_with_zero_pixels() {
        for bad in [
            DeskPlantOverlay::new(DeskPlantVisualStage::Blooming, (f32::NAN, 0.0)),
            DeskPlantOverlay::new(DeskPlantVisualStage::Blooming, (0.0, f32::INFINITY)),
            DeskPlantOverlay::new(DeskPlantVisualStage::Leafy, (-54.0, 0.0)).with_sway(f32::NAN),
            DeskPlantOverlay::new(DeskPlantVisualStage::Leafy, (-54.0, 0.0))
                .with_watered_pulse(f32::NEG_INFINITY),
        ] {
            let mut cv = Canvas::new(192, 192, 1.0).unwrap();
            assert!(!draw_desk_plant(&mut cv, bad, (0.0, 0.0)));
            let frame = cv.into_frame();
            assert_eq!(count_opaque(&frame.rgba), 0);
        }
    }

    #[test]
    fn renders_all_five_stages_unclipped_with_clean_corners_and_progressive_growth() {
        let stages = [
            DeskPlantVisualStage::Seedling,
            DeskPlantVisualStage::Sprout,
            DeskPlantVisualStage::Leafy,
            DeskPlantVisualStage::Budding,
            DeskPlantVisualStage::Blooming,
        ];
        let mut counts = Vec::new();
        for stage in stages {
            let mut cv = Canvas::new(192, 192, 1.0).unwrap();
            let ov = DeskPlantOverlay::new(stage, (-54.0, 0.0)).with_sway(0.35);
            assert!(draw_desk_plant(&mut cv, ov, (0.0, 0.0)));
            let frame = cv.into_frame();
            let diag = frame.diagnostics();
            assert!(diag.opaque_pixels > 500, "盆栽像素过少: {stage:?}");
            assert!(!diag.is_clipped, "盆栽边缘被裁切: {stage:?}");
            for (x, y) in [(0, 0), (191, 0), (0, 191), (191, 191)] {
                let idx = (y * 192 + x) * 4;
                assert_eq!(frame.rgba[idx + 3], 0);
            }
            counts.push(diag.opaque_pixels);
        }
        assert!(
            counts[4] > counts[2] && counts[2] > counts[0],
            "成长阶段像素覆盖应呈渐进增长: {counts:?}"
        );
    }

    #[test]
    fn watered_pulse_adds_visible_droplets() {
        let render = |pulse: f32| {
            let mut cv = Canvas::new(192, 192, 1.0).unwrap();
            draw_desk_plant(
                &mut cv,
                DeskPlantOverlay::new(DeskPlantVisualStage::Blooming, (-54.0, 0.0))
                    .with_sway(0.35)
                    .with_watered_pulse(pulse),
                (0.0, 0.0),
            );
            cv.into_frame()
        };
        let dry = render(0.0);
        let wet = render(0.85);
        assert_ne!(dry.rgba, wet.rgba, "浇水脉冲应叠加清晰水珠差异");
        assert!(wet.diagnostics().opaque_pixels > dry.diagnostics().opaque_pixels);
    }
}
