//! 番茄钟「极简读数胶囊」渲染原语：圆角半透明毛玻璃感胶囊、阶段弧点指示、零字体依赖向量 `MM:SS` 数字与底部进度微条。

use std::f32::consts::{FRAC_PI_2, TAU};

use tiny_skia::{Color, PathBuilder, Transform};

use crate::canvas::{self, Canvas};

/// `192×192` 猫画布内默认右下角安全锚点 `(x, y, w, h)`（避开猫脸、脚掌、气泡区与左上 `focus_ring`）。
pub const POMODORO_CAPSULE_RECT: (f32, f32, f32, f32) = (110.0, 158.0, 72.0, 24.0);
/// 胶囊圆角半径（与高度 `24px` 匹配成正圆端帽）。
const CAPSULE_RADIUS: f32 = 12.0;
/// 左侧阶段圆环逻辑半径。
const RING_RADIUS: f32 = 5.6;
/// 左侧阶段圆环线宽。
const RING_STROKE: f32 = 1.8;
/// 倒计时最大可显示秒数（`99:59`）。
const MAX_DISPLAY_SECS: u32 = 99 * 60 + 59;
/// 向量数字单字宽高与描边线宽。
const DIGIT_W: f32 = 5.4;
const DIGIT_H: f32 = 9.4;
const DIGIT_STROKE: f32 = 1.55;
const DIGIT_GAP: f32 = 2.0;
const COLON_W: f32 = 2.4;

/// 番茄钟「极简读数胶囊」的阶段枚举。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PomodoroCapsulePhase {
    /// 专注阶段：暖琥珀色。
    Focus,
    /// 短休阶段：柔嫩绿色。
    ShortBreak,
    /// 长休阶段：柔嫩绿色。
    LongBreak,
}

/// 番茄钟「极简读数胶囊」纯数据规格。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PomodoroCapsuleSpec {
    /// 当前阶段（专注 / 短休 / 长休）。
    pub phase: PomodoroCapsulePhase,
    /// 剩余秒数（自动钳位至 `0..=5999`，即 `00:00`–`99:59`）。
    pub remaining_secs: u32,
    /// 当前阶段已完成进度 `0.0..=1.0`。
    pub progress: f32,
    /// 是否处于暂停态（柔和暖灰配色 + 中心暂停双竖杠）。
    pub paused: bool,
    /// 是否使用深色毛玻璃主题（`false` 为暖奶白浅色主题）。
    pub dark_mode: bool,
}

impl PomodoroCapsuleSpec {
    /// 构造默认运行中、浅色主题的胶囊读数规格。
    pub const fn new(phase: PomodoroCapsulePhase, remaining_secs: u32, progress: f32) -> Self {
        Self {
            phase,
            remaining_secs,
            progress,
            paused: false,
            dark_mode: false,
        }
    }

    /// 设置暂停状态。
    pub const fn with_paused(mut self, paused: bool) -> Self {
        self.paused = paused;
        self
    }

    /// 设置深/浅色毛玻璃主题。
    pub const fn with_dark_mode(mut self, dark_mode: bool) -> Self {
        self.dark_mode = dark_mode;
        self
    }
}

struct Palette {
    bg_hex: u32,
    bg_alpha: f32,
    sheen_hex: u32,
    sheen_alpha: f32,
    border_hex: u32,
    border_alpha: f32,
    text_hex: u32,
    text_alpha: f32,
    track_hex: u32,
    accent_hex: u32,
    glow_hex: u32,
}

fn palette_for(spec: PomodoroCapsuleSpec) -> Palette {
    let (track_hex, accent_hex, glow_hex) = if spec.paused {
        (0xC8_C1_B8, 0x9B_93_8A, 0xD6_D0_C8)
    } else {
        match spec.phase {
            PomodoroCapsulePhase::Focus => (0xDC_C7_AC, 0xD9_92_45, 0xF4_C9_8E),
            PomodoroCapsulePhase::ShortBreak | PomodoroCapsulePhase::LongBreak => {
                (0xB7_D4_BF, 0x6A_B6_82, 0xB2_E4_C0)
            }
        }
    };
    if spec.dark_mode {
        Palette {
            bg_hex: 0x24_22_20,
            bg_alpha: 0.84,
            sheen_hex: 0xFF_F8_F0,
            sheen_alpha: 0.14,
            border_hex: 0xE8_DE_D2,
            border_alpha: 0.24,
            text_hex: 0xF6_F0_E7,
            text_alpha: if spec.paused { 0.64 } else { 0.94 },
            track_hex,
            accent_hex,
            glow_hex,
        }
    } else {
        Palette {
            bg_hex: 0xFA_F6_EF,
            bg_alpha: 0.86,
            sheen_hex: 0xFF_FF_FF,
            sheen_alpha: 0.44,
            border_hex: 0x9E_95_89,
            border_alpha: 0.34,
            text_hex: 0x3E_36_2E,
            text_alpha: if spec.paused { 0.60 } else { 0.92 },
            track_hex,
            accent_hex,
            glow_hex,
        }
    }
}

/// 在 `cv` 上按 `origin`（通常为 `(0.0, CAT_TOP)`）绘制极简番茄钟读数胶囊。
/// 参数包含非有限值时跳过绘制并返回 `false`。
pub fn draw_pomodoro_capsule(
    cv: &mut Canvas,
    spec: PomodoroCapsuleSpec,
    origin: (f32, f32),
) -> bool {
    draw_pomodoro_capsule_at(cv, spec, POMODORO_CAPSULE_RECT, origin)
}

/// 在指定矩形 `(x, y, w, h)` 上绘制极简番茄钟读数胶囊（供独立迷你浮窗复用）。
pub fn draw_pomodoro_capsule_at(
    cv: &mut Canvas,
    spec: PomodoroCapsuleSpec,
    rect: (f32, f32, f32, f32),
    origin: (f32, f32),
) -> bool {
    let (x, y, w, h) = rect;
    if !spec.progress.is_finite()
        || !origin.0.is_finite()
        || !origin.1.is_finite()
        || !x.is_finite()
        || !y.is_finite()
        || !w.is_finite()
        || !h.is_finite()
        || w < 24.0
        || h < 12.0
    {
        return false;
    }

    let p = spec.progress.clamp(0.0, 1.0);
    let pal = palette_for(spec);
    let t = Transform::from_translate(origin.0, origin.1);
    let r = CAPSULE_RADIUS.min(h * 0.5);

    // 1. 两层克制柔阴影（提升在浅/深与透明桌面上的层次感）
    let shadow_alpha_base = if spec.dark_mode { 0.16 } else { 0.08 };
    if let Some(outer) = canvas::rounded_rect(x - 1.5, y + 0.5, x + w + 1.5, y + h + 2.8, r + 1.5) {
        cv.fill(&outer, rgba(0x1C_16_10, shadow_alpha_base), t);
    }
    if let Some(inner) = canvas::rounded_rect(x - 0.5, y + 0.8, x + w + 0.5, y + h + 1.8, r + 0.5) {
        cv.fill(&inner, rgba(0x1C_16_10, shadow_alpha_base * 1.15), t);
    }

    // 2. 毛玻璃感圆角胶囊主体 + 顶部微高光 + 1px 细腻描边
    if let Some(body) = canvas::rounded_rect(x, y, x + w, y + h, r) {
        cv.fill(&body, rgba(pal.bg_hex, pal.bg_alpha), t);
        cv.clipped(&body, t, |sub| {
            if let Some(sheen) =
                canvas::rounded_rect(x + 2.0, y + 0.8, x + w - 2.0, y + h * 0.44, r * 0.7)
            {
                sub.fill(
                    &sheen,
                    rgba(pal.sheen_hex, pal.sheen_alpha),
                    Transform::identity(),
                );
            }
        });
        cv.stroke(&body, rgba(pal.border_hex, pal.border_alpha), 1.0, t);
    }

    // 3. 左侧阶段圆环进度与中心点（暂停态绘制双竖杠）
    let icon_cx = x + 11.6;
    let icon_cy = y + h * 0.455;
    if let Some(track) = PathBuilder::from_circle(icon_cx, icon_cy, RING_RADIUS) {
        cv.stroke(&track, rgba(pal.track_hex, 0.46), RING_STROKE, t);
    }
    if p > 0.004
        && let Some(arc) = build_arc_path(icon_cx, icon_cy, RING_RADIUS, -FRAC_PI_2, p * TAU)
    {
        cv.stroke(&arc, rgba(pal.glow_hex, 0.28), RING_STROKE + 1.3, t);
        cv.stroke(&arc, rgba(pal.accent_hex, 0.94), RING_STROKE, t);
    }
    if spec.paused {
        draw_pause_bars(cv, icon_cx, icon_cy, pal.accent_hex, t);
    } else if let Some(dot) = PathBuilder::from_circle(icon_cx, icon_cy, 1.9) {
        cv.fill(&dot, rgba(pal.accent_hex, 0.92), t);
    }

    // 4. 中间零字体依赖向量 `MM:SS` 倒计时数字
    let clamped_secs = spec.remaining_secs.min(MAX_DISPLAY_SECS);
    let mins = clamped_secs / 60;
    let secs = clamped_secs % 60;
    let digits = [
        (mins / 10) as u8,
        (mins % 10) as u8,
        (secs / 10) as u8,
        (secs % 10) as u8,
    ];
    let text_color = rgba(pal.text_hex, pal.text_alpha);
    let text_total_w = DIGIT_W * 4.0 + COLON_W + DIGIT_GAP * 4.0;
    let right_start = x + 21.0;
    let right_w = w - 28.0;
    let mut cursor_x = right_start + ((right_w - text_total_w) * 0.5).max(0.0);
    let digit_y = y + (h - DIGIT_H) * 0.43;

    draw_digit(cv, digits[0], cursor_x, digit_y, text_color, t);
    cursor_x += DIGIT_W + DIGIT_GAP;
    draw_digit(cv, digits[1], cursor_x, digit_y, text_color, t);
    cursor_x += DIGIT_W + DIGIT_GAP;
    draw_colon(
        cv,
        cursor_x + COLON_W * 0.5,
        digit_y,
        rgba(
            pal.text_hex,
            if spec.paused { 0.42 } else { pal.text_alpha },
        ),
        t,
    );
    cursor_x += COLON_W + DIGIT_GAP;
    draw_digit(cv, digits[2], cursor_x, digit_y, text_color, t);
    cursor_x += DIGIT_W + DIGIT_GAP;
    draw_digit(cv, digits[3], cursor_x, digit_y, text_color, t);

    // 5. 底部细腻进度微条
    let bar_x = x + 10.0;
    let bar_w = (w - 20.0).max(8.0);
    let bar_h = 1.8;
    let bar_y = y + h - 3.9;
    let bar_r = bar_h * 0.5;
    if let Some(track) = canvas::rounded_rect(bar_x, bar_y, bar_x + bar_w, bar_y + bar_h, bar_r) {
        cv.fill(&track, rgba(pal.track_hex, 0.42), t);
    }
    if p > 0.004 {
        let fill_w = (bar_w * p).max(bar_h);
        if let Some(fill) = canvas::rounded_rect(bar_x, bar_y, bar_x + fill_w, bar_y + bar_h, bar_r)
        {
            cv.fill(&fill, rgba(pal.accent_hex, 0.92), t);
        }
    }

    true
}

fn draw_pause_bars(cv: &mut Canvas, cx: f32, cy: f32, color_hex: u32, t: Transform) {
    let color = rgba(color_hex, 0.95);
    for dx in [-1.35f32, 1.35] {
        let mut pb = PathBuilder::new();
        pb.move_to(cx + dx, cy - 2.0);
        pb.line_to(cx + dx, cy + 2.0);
        if let Some(path) = pb.finish() {
            cv.stroke(&path, color, 1.35, t);
        }
    }
}

fn draw_colon(cv: &mut Canvas, cx: f32, y: f32, color: Color, t: Transform) {
    for dy in [2.6f32, DIGIT_H - 2.6] {
        if let Some(dot) = PathBuilder::from_circle(cx, y + dy, 0.85) {
            cv.fill(&dot, color, t);
        }
    }
}

/// 7 段码掩码：bit 0..=6 依次为 `[a(顶), b(右上), c(右下), d(底), e(左下), f(左上), g(中)]`。
const fn digit_mask(digit: u8) -> u8 {
    match digit {
        0 => 0b011_1111,
        1 => 0b000_0110,
        2 => 0b101_1011,
        3 => 0b100_1111,
        4 => 0b110_0110,
        5 => 0b110_1101,
        6 => 0b111_1101,
        7 => 0b000_0111,
        8 => 0b111_1111,
        9 => 0b110_1111,
        _ => 0,
    }
}

fn draw_digit(cv: &mut Canvas, digit: u8, x: f32, y: f32, color: Color, t: Transform) {
    let mask = digit_mask(digit);
    let x1 = x + DIGIT_W;
    let ym = y + DIGIT_H * 0.5;
    let y1 = y + DIGIT_H;
    let inset = 0.25;
    let segs: [(u8, f32, f32, f32, f32); 7] = [
        (1 << 0, x + inset, y, x1 - inset, y),
        (1 << 1, x1, y + inset, x1, ym - inset),
        (1 << 2, x1, ym + inset, x1, y1 - inset),
        (1 << 3, x + inset, y1, x1 - inset, y1),
        (1 << 4, x, ym + inset, x, y1 - inset),
        (1 << 5, x, y + inset, x, ym - inset),
        (1 << 6, x + inset, ym, x1 - inset, ym),
    ];
    let mut pb = PathBuilder::new();
    let mut any = false;
    for (bit, ax, ay, bx, by) in segs {
        if mask & bit != 0 {
            pb.move_to(ax, ay);
            pb.line_to(bx, by);
            any = true;
        }
    }
    if any && let Some(path) = pb.finish() {
        cv.stroke(&path, color, DIGIT_STROKE, t);
    }
}

fn build_arc_path(
    cx: f32,
    cy: f32,
    radius: f32,
    start_rad: f32,
    sweep_rad: f32,
) -> Option<tiny_skia::Path> {
    let sweep = sweep_rad.clamp(0.0, TAU);
    if sweep <= 1e-4 {
        return None;
    }
    let steps = ((sweep / TAU) * 40.0).ceil().clamp(6.0, 40.0) as usize;
    let mut pb = PathBuilder::new();
    for i in 0..=steps {
        let a = start_rad + sweep * (i as f32 / steps as f32);
        let x = cx + radius * a.cos();
        let y = cy + radius * a.sin();
        if i == 0 {
            pb.move_to(x, y);
        } else {
            pb.line_to(x, y);
        }
    }
    pb.finish()
}

fn rgba(hex: u32, alpha: f32) -> Color {
    let r = ((hex >> 16) & 0xFF) as u8;
    let g = ((hex >> 8) & 0xFF) as u8;
    let b = (hex & 0xFF) as u8;
    let a = (alpha.clamp(0.0, 1.0) * 255.0).round() as u8;
    Color::from_rgba8(r, g, b, a)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::{self, SceneOverlays};
    use whisker_core::{pose::Pose, rig::RigPose};

    fn assert_premul_safe(rgba: &[u8]) {
        for (i, px) in rgba.chunks_exact(4).enumerate() {
            assert!(
                px[0] <= px[3] && px[1] <= px[3] && px[2] <= px[3],
                "预乘 Alpha 越界 at pixel {i}: {px:?}"
            );
        }
    }

    #[test]
    fn guards_non_finite_inputs_with_zero_pixels() {
        for bad in [
            PomodoroCapsuleSpec::new(PomodoroCapsulePhase::Focus, 1500, f32::NAN),
            PomodoroCapsuleSpec::new(PomodoroCapsulePhase::ShortBreak, 300, f32::INFINITY),
            PomodoroCapsuleSpec::new(PomodoroCapsulePhase::LongBreak, 900, f32::NEG_INFINITY),
        ] {
            let mut cv = Canvas::new(192, 192, 1.0).unwrap();
            assert!(!draw_pomodoro_capsule(&mut cv, bad, (0.0, 0.0)));
            assert!(cv.into_frame().rgba.chunks_exact(4).all(|px| px[3] == 0));
        }
    }

    #[test]
    fn renders_all_states_themes_digits_and_progress_bounds_unclipped() {
        let render = |spec: PomodoroCapsuleSpec| {
            let mut cv = Canvas::new(192, 192, 1.0).unwrap();
            assert!(draw_pomodoro_capsule(&mut cv, spec, (0.0, 0.0)));
            cv.into_frame()
        };

        let focus_light = render(PomodoroCapsuleSpec::new(
            PomodoroCapsulePhase::Focus,
            25 * 60,
            0.5,
        ));
        let break_light = render(PomodoroCapsuleSpec::new(
            PomodoroCapsulePhase::ShortBreak,
            5 * 60,
            0.5,
        ));
        let long_break_dark = render(
            PomodoroCapsuleSpec::new(PomodoroCapsulePhase::LongBreak, 59 * 60 + 59, 1.0)
                .with_dark_mode(true),
        );
        let paused_light = render(
            PomodoroCapsuleSpec::new(PomodoroCapsulePhase::Focus, 25 * 60, 0.5).with_paused(true),
        );
        let zero_time = render(PomodoroCapsuleSpec::new(
            PomodoroCapsulePhase::Focus,
            0,
            0.0,
        ));

        for frame in [
            &focus_light,
            &break_light,
            &long_break_dark,
            &paused_light,
            &zero_time,
        ] {
            assert_premul_safe(&frame.rgba);
            let diag = frame.diagnostics();
            assert!(diag.opaque_pixels > 800, "胶囊可见像素过少");
            assert!(!diag.is_clipped, "胶囊不得触边裁切");
            for (x, y) in [(0, 0), (191, 0), (0, 191), (191, 191)] {
                let idx = (y * 192 + x) * 4;
                assert_eq!(frame.rgba[idx + 3], 0);
            }
        }

        assert_ne!(focus_light.rgba, break_light.rgba, "专注与休息配色应区分");
        assert_ne!(focus_light.rgba, paused_light.rgba, "运行与暂停态应区分");
        assert_ne!(
            focus_light.rgba, long_break_dark.rgba,
            "深浅主题与时间数字应区分"
        );
        assert_ne!(focus_light.rgba, zero_time.rgba, "00:00 与 25:00 应区分");
    }

    #[test]
    fn scene_overlays_none_is_zero_diff_and_some_renders_cleanly_at_2x() {
        let rig = RigPose::from_pose(&Pose::default());
        let look = crate::cat::Look::orange();

        let base = scene::render_rig_with_style(
            &rig,
            &look,
            None,
            None,
            None,
            2.0,
            &[],
            scene::ShadowStyle::Dark,
            None,
            None,
            None,
            None,
            None,
            None,
            scene::SceneStyle::default(),
        )
        .unwrap();
        let none_ov = scene::render_rig_with_scene_overlays_ext(
            &rig,
            &look,
            None,
            None,
            None,
            2.0,
            &[],
            scene::ShadowStyle::Dark,
            None,
            None,
            None,
            None,
            None,
            None,
            scene::SceneStyle::default(),
            SceneOverlays::default(),
        )
        .unwrap();
        assert_eq!(
            base.frame.rgba, none_ov.frame.rgba,
            "None 叠层必须逐像素 0-diff"
        );

        let spec = PomodoroCapsuleSpec::new(PomodoroCapsulePhase::Focus, 25 * 60, 0.35);
        let with_capsule = scene::render_rig_with_scene_overlays_ext(
            &rig,
            &look,
            None,
            None,
            None,
            2.0,
            &[],
            scene::ShadowStyle::Dark,
            None,
            None,
            None,
            None,
            None,
            None,
            scene::SceneStyle::default(),
            SceneOverlays {
                pomodoro_capsule: Some(spec),
                idle_theater: None,
                focus_guard: None,
                ritual_fx: None,
                celebration: None,
                mood_spark: None,
                wind_down_glow: None,
                night_lamp: None,
                rest_cup: None,
                stretch_arc: None,
                dew_drop: None,
                morning_sun: None,
            },
        )
        .unwrap();
        assert_premul_safe(&with_capsule.frame.rgba);
        assert!(!with_capsule.frame.diagnostics().is_clipped);
        assert_ne!(base.frame.rgba, with_capsule.frame.rgba);
    }
}
