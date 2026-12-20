//! 今日陪伴高光贴纸卡原语（ID-82）：输出 384×416 透明圆角暖杏奶白留念卡，上方居中展示猫咪与配饰，底部展示脱敏专注/猫步/心情徽章。

use tiny_skia::{Color, Path, PathBuilder, Transform};
use whisker_core::rig::RigPose;

use crate::{
    canvas::{self, Canvas},
    cat::{self, AccessoryKind, Look},
    frame::Frame,
    text::{self, Font},
};

/// 贴纸卡逻辑尺寸（按 2× 渲染输出 `384×416` 高清透明 PNG）。
pub const HIGHLIGHT_CARD_LOGICAL_SIZE: (u32, u32) = (192, 208);
/// 贴纸卡默认清晰度倍率（`192×2 = 384`，`208×2 = 416`）。
pub const HIGHLIGHT_CARD_SCALE: f32 = 2.0;

const CARD_X: f32 = 6.0;
const CARD_Y: f32 = 6.0;
const CARD_W: f32 = 180.0;
const CARD_H: f32 = 194.0;
const CARD_RADIUS: f32 = 22.0;

/// 贴纸卡底部徽章栏展示的脱敏今日陪伴高光数据。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HighlightCardData {
    /// 卡片标题或猫咪昵称（如 `"团子 · 今日陪伴"`；空白时回落 `"小猫 · 今日陪伴"`）。
    pub title: String,
    /// 今日专注分钟数（如 `45`）。
    pub focus_minutes: u32,
    /// 今日猫步数（如 `1280`）。
    pub paw_steps: u32,
    /// 今日心情短标签（如 `"暖洋洋"`；空白时回落 `"惬意"`）。
    pub mood_label: String,
}

impl Default for HighlightCardData {
    fn default() -> Self {
        Self {
            title: "团子 · 今日陪伴".to_string(),
            focus_minutes: 45,
            paw_steps: 1280,
            mood_label: "暖洋洋".to_string(),
        }
    }
}

/// 渲染 `384×416` 圆角暖杏/奶白「今日陪伴高光贴纸卡」（圆角外全透明、预乘 alpha 安全）。
pub fn render_highlight_card(
    rig: &RigPose,
    palette: &Look,
    accessory: AccessoryKind,
    data: &HighlightCardData,
) -> Frame {
    let font = Font::load_system().ok();
    render_highlight_card_with_font(rig, palette, accessory, data, font.as_ref())
}

/// 指定可选字体的内部入口（便于离线验证无系统字体环境时的纯矢量回落路径）。
fn render_highlight_card_with_font(
    rig: &RigPose,
    palette: &Look,
    accessory: AccessoryKind,
    data: &HighlightCardData,
    font: Option<&Font>,
) -> Frame {
    let (lw, lh) = HIGHLIGHT_CARD_LOGICAL_SIZE;
    let Some(mut cv) = Canvas::new(lw, lh, HIGHLIGHT_CARD_SCALE) else {
        return Frame::empty(
            lw * HIGHLIGHT_CARD_SCALE as u32,
            lh * HIGHLIGHT_CARD_SCALE as u32,
        );
    };

    let safe_rig = cat::finite_rig(*rig);
    let effective_look = if accessory == AccessoryKind::None {
        *palette
    } else {
        palette.with_accessory(accessory)
    };

    // 柔和外阴影（位于 6px 留白区内，确保 4 角全透明且零边缘裁切）
    if let Some(shadow) = rounded_rect(CARD_X, CARD_Y + 2.4, CARD_W, CARD_H, CARD_RADIUS) {
        cv.fill(&shadow, rgba(0x52_3A_26, 0.11), Transform::identity());
    }

    let Some(card_path) = rounded_rect(CARD_X, CARD_Y, CARD_W, CARD_H, CARD_RADIUS) else {
        return cv.into_frame();
    };

    // 卡片底色：暖奶白/暖杏柔光层次
    cv.fill(&card_path, rgba(0xFF_FA_F1, 0.99), Transform::identity());
    cv.clipped(&card_path, Transform::identity(), |sub| {
        if let Some(top_glow) = ellipse(96.0, 26.0, 108.0, 56.0) {
            sub.fill(&top_glow, rgba(0xFF_FE_FA, 0.72), Transform::identity());
        }
        if let Some(bottom_blush) = ellipse(96.0, 196.0, 118.0, 62.0) {
            sub.fill(&bottom_blush, rgba(0xF8_E4_C8, 0.62), Transform::identity());
        }
        draw_card_decor(sub);

        // 猫咪展示舞台光环与柔和接触影
        if let Some(halo) = ellipse(96.0, 74.0, 58.0, 46.0) {
            sub.fill(&halo, rgba(0xFF_F0_DA, 0.76), Transform::identity());
        }
        if let Some(ground) = ellipse(96.0, 121.5, 36.0, 6.0) {
            sub.fill(&ground, rgba(0x5A_3F_2B, 0.13), Transform::identity());
        }
    });

    // 双层温润卡片描边
    cv.stroke(
        &card_path,
        rgba(0xD8_B6_92, 0.92),
        1.35,
        Transform::identity(),
    );
    if let Some(inner_border) = rounded_rect(
        CARD_X + 3.4,
        CARD_Y + 3.4,
        CARD_W - 6.8,
        CARD_H - 6.8,
        CARD_RADIUS - 3.0,
    ) {
        cv.stroke(
            &inner_border,
            rgba(0xF2_DD_C2, 0.85),
            0.85,
            Transform::identity(),
        );
    }

    draw_bottom_badge_bar(&mut cv, data, font);
    let mut frame = cv.into_frame();
    // 矢量按 1.56× 栅格化猫咪，按实心包围盒精确居中贴入上方展示区，保证双耳完整且零裁切
    if let Some(cat_frame) =
        cat::render_rig(&safe_rig, &effective_look, HIGHLIGHT_CARD_SCALE * 0.78)
    {
        blit_cat_centered(&mut frame, &cat_frame);
    }
    frame
}

fn draw_card_decor(cv: &mut Canvas) {
    // 左上、右上点缀暖金四角星芒，增添手账贴纸感
    draw_sparkle(cv, 26.0, 26.0, 4.6, 0xEC_BD_62, 0.82);
    draw_sparkle(cv, 35.0, 35.0, 2.3, 0xF2_CE_82, 0.72);
    draw_sparkle(cv, 166.0, 28.0, 4.2, 0xEC_BD_62, 0.80);
    draw_sparkle(cv, 157.0, 20.0, 2.1, 0xF2_CE_82, 0.70);

    // 右上角一枚极淡的肉垫暗纹
    let paw_color = rgba(0xE8_CE_B0, 0.36);
    if let Some(pad) = ellipse(160.0, 56.0, 5.2, 4.0) {
        cv.fill(&pad, paw_color, Transform::identity());
    }
    for (dx, dy) in [(-4.8, -4.2), (-1.6, -6.0), (1.8, -6.0), (4.8, -4.0)] {
        if let Some(toe) = PathBuilder::from_circle(160.0 + dx, 56.0 + dy, 1.55) {
            cv.fill(&toe, paw_color, Transform::identity());
        }
    }
}

fn draw_bottom_badge_bar(cv: &mut Canvas, data: &HighlightCardData, font: Option<&Font>) {
    let bx = 16.0;
    let by = 134.0;
    let bw = 160.0;
    let bh = 56.0;
    if let Some(panel) = rounded_rect(bx, by, bw, bh, 13.0) {
        cv.outlined(
            &panel,
            rgba(0xFF_FD_F9, 0.94),
            rgba(0xE2_C7_A6, 0.92),
            1.0,
            Transform::identity(),
        );
    }

    // 标题行与心情胶囊
    let raw_title = data.title.trim();
    let title = if raw_title.is_empty() {
        "小猫 · 今日陪伴"
    } else {
        raw_title
    };
    let raw_mood = data.mood_label.trim();
    let mood = if raw_mood.is_empty() {
        "惬意"
    } else {
        raw_mood
    };

    // 左侧小暖星图标 + 昵称标题
    draw_sparkle(cv, 26.5, 148.0, 3.6, 0xE8_9A_4B, 0.95);
    draw_label_line(
        cv,
        font,
        title,
        (34.0, 141.5),
        10.5,
        86.0,
        rgba(0x4A_35_25, 0.96),
    );

    // 右侧心情暖杏胶囊
    if let Some(pill) = rounded_rect(124.0, 140.5, 45.0, 15.0, 7.5) {
        cv.outlined(
            &pill,
            rgba(0xFB_E6_C4, 0.96),
            rgba(0xDE_B2_75, 0.85),
            0.8,
            Transform::identity(),
        );
    }
    draw_centered_label(
        cv,
        font,
        mood,
        (127.0, 142.2),
        8.6,
        39.0,
        rgba(0x7B_4F_1E, 0.96),
    );

    // 柔和水平分隔线
    let mut div = PathBuilder::new();
    div.move_to(24.0, 160.5);
    div.line_to(168.0, 160.5);
    if let Some(line) = div.finish() {
        cv.stroke(&line, rgba(0xED_DA_C0, 0.90), 0.75, Transform::identity());
    }

    // 左下专注分钟徽章（柔薄荷绿）
    if let Some(focus_pill) = rounded_rect(22.0, 165.5, 71.0, 18.5, 9.2) {
        cv.outlined(
            &focus_pill,
            rgba(0xEC_F6_EE, 0.98),
            rgba(0xBD_DC_C4, 0.90),
            0.8,
            Transform::identity(),
        );
    }
    if let Some(clock_dot) = PathBuilder::from_circle(30.5, 174.8, 3.1) {
        cv.outlined(
            &clock_dot,
            rgba(0x7C_C2_8F, 0.95),
            rgba(0x3D_6E_4A, 0.88),
            0.7,
            Transform::identity(),
        );
    }
    let focus_text = format!("专注 {}m", data.focus_minutes.min(9999));
    draw_label_line(
        cv,
        font,
        &focus_text,
        (36.5, 169.0),
        9.0,
        52.0,
        rgba(0x36_5B_40, 0.96),
    );

    // 右下今日猫步徽章（暖蜜桃橘）
    if let Some(steps_pill) = rounded_rect(99.0, 165.5, 71.0, 18.5, 9.2) {
        cv.outlined(
            &steps_pill,
            rgba(0xFD_F0_E4, 0.98),
            rgba(0xE8_C7_A6, 0.90),
            0.8,
            Transform::identity(),
        );
    }
    if let Some(paw_dot) = PathBuilder::from_circle(107.5, 174.8, 3.1) {
        cv.outlined(
            &paw_dot,
            rgba(0xE9_A2_63, 0.95),
            rgba(0x82_4D_22, 0.85),
            0.7,
            Transform::identity(),
        );
    }
    let steps_text = format!("猫步 {}", data.paw_steps.min(999_999));
    draw_label_line(
        cv,
        font,
        &steps_text,
        (113.5, 169.0),
        9.0,
        52.0,
        rgba(0x73_48_25, 0.96),
    );
}

fn draw_label_line(
    cv: &mut Canvas,
    font: Option<&Font>,
    text_str: &str,
    pos: (f32, f32),
    size: f32,
    max_width: f32,
    color: Color,
) {
    if let Some(f) = font {
        let fitted = truncate_single_line(f, size, text_str, max_width);
        let lay = text::layout(f, size, &fitted, max_width + 4.0);
        text::draw(cv, f, &lay, pos, color);
    } else {
        draw_fallback_bar(cv, text_str, pos.0, pos.1 + size * 0.45, max_width, color);
    }
}

fn draw_centered_label(
    cv: &mut Canvas,
    font: Option<&Font>,
    text_str: &str,
    pos: (f32, f32),
    size: f32,
    box_width: f32,
    color: Color,
) {
    if let Some(f) = font {
        let fitted = truncate_single_line(f, size, text_str, box_width);
        let lay = text::layout(f, size, &fitted, box_width + 4.0);
        let dx = ((box_width - lay.width) * 0.5).max(0.0);
        text::draw(cv, f, &lay, (pos.0 + dx, pos.1), color);
    } else {
        draw_fallback_bar(
            cv,
            text_str,
            pos.0 + 4.0,
            pos.1 + size * 0.45,
            box_width - 8.0,
            color,
        );
    }
}

/// 单行防溢出截断：超出 `max_width` 时自动裁切并附加省略号 `…`。
fn truncate_single_line(font: &Font, size: f32, raw: &str, max_width: f32) -> String {
    let clean: String = raw
        .chars()
        .map(|c| if c == '\n' || c == '\r' { ' ' } else { c })
        .collect();
    let full = text::layout(font, size, &clean, f32::INFINITY);
    if full.width <= max_width {
        return clean;
    }
    let chars: Vec<char> = clean.chars().collect();
    let mut lo = 0usize;
    let mut hi = chars.len();
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let mut cand: String = chars[..mid].iter().collect();
        cand.push('…');
        let w = text::layout(font, size, &cand, f32::INFINITY).width;
        if w <= max_width {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    let mut out: String = chars[..lo].iter().collect();
    out.push('…');
    out
}

/// 零外部字体环境下的极简矢量占位符（根据文本长度与哈希生成稳定圆角小字块）。
fn draw_fallback_bar(cv: &mut Canvas, s: &str, x: f32, cy: f32, max_w: f32, color: Color) {
    let mut cur_x = x;
    for ch in s.chars().take(10) {
        let w = if ch.is_ascii_alphanumeric() { 3.4 } else { 4.8 };
        if cur_x + w > x + max_w {
            break;
        }
        if !ch.is_whitespace()
            && let Some(pill) = rounded_rect(cur_x, cy - 1.6, w, 3.2, 1.4)
        {
            cv.fill(&pill, color, Transform::identity());
        }
        cur_x += w + 1.4;
    }
}

fn draw_sparkle(cv: &mut Canvas, cx: f32, cy: f32, r: f32, hex: u32, alpha: f32) {
    let inner = r * 0.28;
    let mut pb = PathBuilder::new();
    pb.move_to(cx, cy - r);
    pb.line_to(cx + inner, cy - inner);
    pb.line_to(cx + r, cy);
    pb.line_to(cx + inner, cy + inner);
    pb.line_to(cx, cy + r);
    pb.line_to(cx - inner, cy + inner);
    pb.line_to(cx - r, cy);
    pb.line_to(cx - inner, cy - inner);
    pb.close();
    if let Some(path) = pb.finish() {
        cv.fill(&path, rgba(hex, alpha), Transform::identity());
    }
}

fn rounded_rect(x: f32, y: f32, w: f32, h: f32, radius: f32) -> Option<Path> {
    let r = radius.clamp(0.0, (w * 0.5).min(h * 0.5));
    let k = r * 0.552_284_8;
    let (x2, y2) = (x + w, y + h);
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x2 - r, y);
    pb.cubic_to(x2 - r + k, y, x2, y + r - k, x2, y + r);
    pb.line_to(x2, y2 - r);
    pb.cubic_to(x2, y2 - r + k, x2 - r + k, y2, x2 - r, y2);
    pb.line_to(x + r, y2);
    pb.cubic_to(x + r - k, y2, x, y2 - r + k, x, y2 - r);
    pb.line_to(x, y + r);
    pb.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    pb.close();
    pb.finish()
}

/// 将预乘 RGBA 猫帧按其非透明包围盒居中贴入卡片上方展示区（x 居中于 192，底缘对齐 y=244）。
fn blit_cat_centered(dst: &mut Frame, src: &Frame) {
    let (sw, sh) = (src.width as i32, src.height as i32);
    let (dw, dh) = (dst.width as i32, dst.height as i32);
    let (mut min_x, mut max_x) = (sw, 0);
    let (mut min_y, mut max_y) = (sh, 0);
    for y in 0..sh {
        for x in 0..sw {
            let a = src.rgba[((y * sw + x) * 4 + 3) as usize];
            if a > 12 {
                min_x = min_x.min(x);
                max_x = max_x.max(x);
                min_y = min_y.min(y);
                max_y = max_y.max(y);
            }
        }
    }
    if min_x > max_x || min_y > max_y {
        return;
    }
    let cat_cx = (min_x + max_x) / 2;
    let dx = dw / 2 - cat_cx;
    let dy = (244 - max_y).max(26 - min_y);
    let clip_top = 20;
    let clip_bottom = 262;
    let clip_left = 18;
    let clip_right = dw - 18;
    for sy in min_y..=max_y {
        let ty = dy + sy;
        if ty < clip_top || ty >= clip_bottom || ty >= dh {
            continue;
        }
        for sx in min_x..=max_x {
            let tx = dx + sx;
            if tx < clip_left || tx >= clip_right || tx >= dw {
                continue;
            }
            let si = ((sy * sw + sx) * 4) as usize;
            let sa = src.rgba[si + 3] as f32 / 255.0;
            if sa <= 0.0 {
                continue;
            }
            let di = ((ty * dw + tx) * 4) as usize;
            let inv = 1.0 - sa;
            for c in 0..4 {
                let s_ch = src.rgba[si + c] as f32;
                let d_ch = dst.rgba[di + c] as f32;
                dst.rgba[di + c] = (s_ch + d_ch * inv).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
}

fn ellipse(cx: f32, cy: f32, rx: f32, ry: f32) -> Option<Path> {
    canvas::oval(cx - rx, cy - ry, cx + rx, cy + ry)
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
    use whisker_core::pose::{BodyMode, Emotion, Pose};

    fn sample_rig() -> RigPose {
        RigPose::from_pose(&Pose {
            mode: BodyMode::Sit,
            emotion: Emotion::Happy,
            ..Pose::default()
        })
    }

    #[test]
    fn renders_hd_rounded_card_with_transparent_corners_and_premul_safety() {
        let frame = render_highlight_card(
            &sample_rig(),
            &Look::orange(),
            AccessoryKind::Bowtie,
            &HighlightCardData::default(),
        );
        assert_eq!((frame.width, frame.height), (384, 416));
        let diag = frame.diagnostics();
        assert!(!diag.empty && diag.opaque_pixels > 40_000);
        assert!(!diag.is_clipped, "贴纸卡外缘不应被裁切");
        for (x, y) in [(0, 0), (383, 0), (0, 415), (383, 415)] {
            assert!(!frame.is_opaque_at(x, y), "角点 ({x},{y}) 应保持全透明");
        }
        for px in frame.rgba.chunks_exact(4) {
            assert!(px[0] <= px[3] && px[1] <= px[3] && px[2] <= px[3]);
        }
    }

    #[test]
    fn different_highlight_data_and_non_finite_rig_produce_safe_distinct_output() {
        let mut bad_rig = sample_rig();
        bad_rig.head_tilt = f32::NAN;
        bad_rig.pelvis[0] = f32::INFINITY;

        let a = render_highlight_card(
            &bad_rig,
            &Look::orange(),
            AccessoryKind::Bowtie,
            &HighlightCardData {
                title: "团子 · 今日陪伴".to_string(),
                focus_minutes: 45,
                paw_steps: 1280,
                mood_label: "暖洋洋".to_string(),
            },
        );
        let b = render_highlight_card(
            &bad_rig,
            &Look::orange(),
            AccessoryKind::Bowtie,
            &HighlightCardData {
                title: "小橘子超长昵称自动截断测试卡片标题".to_string(),
                focus_minutes: 120,
                paw_steps: 5400,
                mood_label: "元气满满".to_string(),
            },
        );
        assert_ne!(a.rgba, b.rgba, "不同高光数据应产出明显像素差异");
        assert!(!a.diagnostics().is_clipped && !b.diagnostics().is_clipped);

        // 验证无系统字体环境下的纯矢量回落路径同样安全且区分内容
        let fa = render_highlight_card_with_font(
            &sample_rig(),
            &Look::orange(),
            AccessoryKind::None,
            &HighlightCardData::default(),
            None,
        );
        let fb = render_highlight_card_with_font(
            &sample_rig(),
            &Look::orange(),
            AccessoryKind::None,
            &HighlightCardData {
                title: "A".to_string(),
                focus_minutes: 5,
                paw_steps: 12,
                mood_label: "OK".to_string(),
            },
            None,
        );
        assert_ne!(fa.rgba, fb.rgba);
        assert!(!fa.diagnostics().is_clipped);
    }
}
