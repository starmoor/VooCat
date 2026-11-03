//! 鱼形铭牌直接刻字、落字砸入金色碎屑、退格金属屑与可闪动输入光标绘制（确定性参数驱动，无 OS 依赖）。

use std::f32::consts::{PI, TAU};

use tiny_skia::{PathBuilder, Transform};

use super::{circle, finite, four_point_star, line, unit01};
use crate::{
    canvas::{self, Canvas},
    cat::{LINE, Look, rgb, rgba},
    text::{self, Font},
};

/// 铭牌此刻的样子。刻了什么字另行传给画法，铭牌本身不带字符串。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tag {
    /// 最后一个字砸进去的进度，0 刚落刀，1 刻好了。没有字时无所谓。
    pub engrave: f32,
    /// 绕牌心晃动的角度，度。
    pub tilt: f32,
    /// 退格抹掉末尾字符的特效进度，0 刚抹除（迸出金属屑），1 已平息。
    pub erase: f32,
    /// 未聚焦占位提示态（柔和浅刻文字）；聚焦刻字后为 `false`。
    pub dimmed: bool,
    /// 刻字输入光标是否点亮（约 530ms 节拍闪动）；空名与有字时均位于刻槽横线上方。
    pub caret_on: bool,
}

impl Default for Tag {
    fn default() -> Self {
        Tag {
            engrave: 1.0,
            tilt: 0.0,
            erase: 1.0,
            dimmed: false,
            caret_on: true,
        }
    }
}

/// 刻字区能刻多宽。八个中文字刚好刻满，两头还给环和鱼尾留着空。
const TAG_TEXT_WIDTH: f32 = 96.0;
/// 刻字的字号，字少时用这么大，字多了按格子的宽度缩。
const TAG_TEXT_SIZE: f32 = 13.0;
/// 铭牌最多刻这么多字，与开箱时名字的上限一致。多出来的不刻。
pub const TAG_MAX_CHARS: usize = 8;
/// 字形的视觉中心离基线多远，按字号的比例估。中文字身坐在基线上方。
const GLYPH_CENTER: f32 = 0.38;
/// 刻字中心相对牌心的纵向微调（略上移，给下方书写基线凹槽留出清晰呼吸感）。
const TEXT_CENTER_Y: f32 = -1.6;
/// 书写基线凹槽横线的纵向坐标：严格位于文字与光标下方，绝不穿透字形或光标。
const GROOVE_Y: f32 = 7.6;
/// 输入光标竖线的上/下端点（严格位于 `GROOVE_Y` 上方）。
const CARET_TOP_Y: f32 = -8.0;
const CARET_BOT_Y: f32 = 5.4;

/// 把鱼形铭牌画到画布上，牌心落在 `center`。`name` 是已经刻好的字：
/// - 新字按 `engrave` 从大缩小砸进铭牌，伴随牌身微抖、金色光环、星芒与金色碎屑；
/// - 退格按 `erase` 在末尾处扬起一小片金属屑与轻抖；
/// - 聚焦态下根据 `caret_on` 在基线横槽上方（空名居中、有字尾随）绘制闪动输入光标。
pub fn draw_tag(
    cv: &mut Canvas,
    look: &Look,
    tag: Tag,
    name: &str,
    font: Option<&Font>,
    center: (f32, f32),
) -> Option<()> {
    let engrave = unit01(tag.engrave);
    let erase = unit01(tag.erase);
    let tilt = finite(tag.tilt, 0.0).clamp(-15.0, 15.0);
    // 敲字砸入瞬间牌身带弹性缩放回弹与确定性微抖，退格时轻微反冲轻晃。
    let bump = if engrave < 1.0 {
        1.0 + 0.055 * (engrave * PI).sin()
    } else if erase < 1.0 {
        1.0 - 0.025 * (erase * PI).sin()
    } else {
        1.0
    };
    let mut shake_x = 0.0f32;
    let mut shake_y = 0.0f32;
    if engrave < 1.0 {
        let damp = 1.0 - engrave;
        shake_x += (engrave * TAU * 2.5).sin() * 1.6 * damp;
        shake_y += (engrave * TAU * 2.0).cos() * 1.2 * damp;
    }
    if erase < 1.0 {
        let damp = 1.0 - erase;
        shake_x -= (erase * PI * 2.0).sin() * 1.1 * damp;
    }
    let t = Transform::from_scale(bump, bump)
        .post_concat(canvas::rotate_about((0.0, 0.0), tilt))
        .post_translate(
            finite(center.0, 0.0) + shake_x,
            finite(center.1, 0.0) + shake_y,
        );
    let gold = rgb(0xF4_C5_4A);
    let gold_deep = rgb(0xD8_9D_28);
    let gold_hi = rgb(0xFF_F4_C2);

    // 1. 缝线红皮项圈带 + 金属扣环
    let collar = canvas::rounded_rect(64.0, -8.5, 92.0, 8.5, 4.5)?;
    cv.outlined(&collar, rgb(0xD9_48_4F), look.outline, LINE * 0.72, t);
    if let Some(stitch) = line((70.0, 0.0), (86.0, 0.0)) {
        cv.stroke(&stitch, rgba(0xFF_E4_C8, 175), 1.4, t);
    }
    let ring = circle((58.5, 0.0), 5.6)?;
    cv.outlined(&ring, gold_hi, look.outline, 2.2, t);
    if let Some(hole) = circle((58.5, 0.0), 2.3) {
        cv.fill(&hole, rgb(0x6B_4A_22), t);
    }

    // 2. 精致分叉小鱼尾 + 饱满圆润金属鱼身（带倒角高光、内嵌刻槽与右侧小鱼眼浮雕）
    let mut tail_pb = PathBuilder::new();
    tail_pb.move_to(-60.0, -3.0);
    tail_pb.quad_to(-75.0, -17.0, -89.5, -12.5);
    tail_pb.quad_to(-80.0, 0.0, -89.5, 12.5);
    tail_pb.quad_to(-75.0, 17.0, -60.0, 3.0);
    tail_pb.close();
    let tail = tail_pb.finish()?;
    let body = canvas::oval(-66.0, -25.5, 55.0, 25.5)?;
    cv.outlined_union(&[&tail, &body], gold, look.outline, LINE, t);

    cv.clipped(&body, t, |layer| {
        if let Some(rim_shade) = canvas::oval(-68.0, 11.0, 56.0, 32.0) {
            layer.fill(&rim_shade, rgba(0xC9_8A_1D, 120), Transform::identity());
        }
        if let Some(gloss) = canvas::oval(-52.0, -22.5, 22.0, -11.5) {
            layer.fill(&gloss, rgba(0xFF_FB_E0, 155), Transform::identity());
        }
        if let Some(inner_ring) = canvas::oval(-58.0, -19.5, 47.0, 19.5) {
            layer.stroke(&inner_ring, gold_deep, 1.4, Transform::identity());
        }
        // 中央浅凹刻字铭牌槽（上缘暖暗影 + 下缘亮金倒角高光）
        if let Some(slot) = canvas::rounded_rect(-50.0, -11.5, 34.0, 11.5, 5.5) {
            layer.fill(&slot, rgba(0xD8_9D_28, 38), Transform::identity());
            layer.stroke(&slot, rgba(0xA66E16, 78), 1.0, Transform::identity());
        }
        if let Some(bevel) = line((-44.0, 11.8), (28.0, 11.8)) {
            layer.stroke(&bevel, rgba(0xFF_F7_D4, 155), 1.0, Transform::identity());
        }
        if let Some(eye) = circle((40.0, -4.5), 2.6) {
            layer.fill(&eye, rgb(0x9E6816), Transform::identity());
        }
    });

    // 3. 书写基线凹槽：始终位于文字与光标下方（y = GROOVE_Y），绝不横穿字形或光标。
    let groove_col = if tag.dimmed {
        rgba(0xB9_83_2B, 140)
    } else {
        rgba(0xA66E16, 175)
    };
    if let Some(groove) = line((-44.0, GROOVE_Y), (28.0, GROOVE_Y)) {
        cv.stroke(&groove, groove_col, 1.25, t);
    }

    let chars: Vec<char> = name
        .chars()
        .filter(|c| !c.is_control())
        .take(TAG_MAX_CHARS)
        .collect();
    let Some(font) = font.filter(|_| !chars.is_empty()) else {
        if !tag.dimmed && tag.caret_on {
            draw_caret(cv, -4.0, t);
        }
        if erase < 1.0 {
            draw_erase_shavings(cv, (-4.0, TEXT_CENTER_Y), erase, t);
        }
        return Some(());
    };

    // 字多了就按格子的宽度缩字号，八个字（含中英文与标点）刚好铺满刻字区（避开右侧小鱼眼）
    let mut size = TAG_TEXT_SIZE.min((TAG_TEXT_WIDTH - 8.0) / chars.len() as f32);
    let measure = |sz: f32| -> Vec<f32> {
        chars
            .iter()
            .map(|c| text::layout(font, sz, &c.to_string(), f32::MAX).width)
            .collect()
    };
    let mut widths = measure(size);
    let total_w: f32 = widths.iter().sum();
    let max_span = 72.0;
    if total_w > max_span && total_w.is_finite() {
        size = (size * (max_span / total_w)).max(7.5);
        widths = measure(size);
    }
    let total_w: f32 = widths.iter().sum();
    let mut x = -total_w / 2.0 - 4.0;
    let (ink, hi_ink) = if tag.dimmed {
        (rgba(0x8A_5B_1B, 175), rgba(0xFF_F7_CC, 130))
    } else {
        (rgb(0x5E_37_08), rgba(0xFF_F9_D6, 210))
    };
    for (i, ch) in chars.iter().enumerate() {
        let width = widths[i];
        let last = i + 1 == chars.len();
        // 最后一字从大缩小砸入黄铜，并带轻微纵向落印位移
        let remain = if last && !tag.dimmed {
            (1.0 - engrave).powi(2)
        } else {
            0.0
        };
        let zoom = 1.0 + 0.62 * remain;
        let slam_dy = -3.2 * remain;
        let laid = text::layout(font, size * zoom, &ch.to_string(), f32::MAX);
        let at = (
            x + width * (1.0 - zoom) / 2.0,
            TEXT_CENTER_Y + GLYPH_CENTER * size * zoom - laid.ascent + slam_dy,
        );
        text::draw_t(cv, font, &laid, (at.0 + 0.6, at.1 + 1.0), hi_ink, t);
        text::draw_t(cv, font, &laid, at, ink, t);
        if last && !tag.dimmed && engrave < 1.0 {
            draw_engrave_sparks(cv, (x + width / 2.0, TEXT_CENTER_Y), engrave, t);
        }
        x += width;
    }
    if !tag.dimmed && tag.caret_on {
        let caret_x = (x + 1.8).clamp(-44.0, 30.5);
        draw_caret(cv, caret_x, t);
    }
    if erase < 1.0 {
        draw_erase_shavings(cv, ((x + 3.0).clamp(-42.0, 28.0), TEXT_CENTER_Y), erase, t);
    }
    Some(())
}

/// 在基线横槽上方绘制柔和清晰的输入光标竖线（带微弱亮金描边保证对比度）。
fn draw_caret(cv: &mut Canvas, x: f32, t: Transform) {
    if let Some(hi) = line((x + 0.7, CARET_TOP_Y), (x + 0.7, CARET_BOT_Y)) {
        cv.stroke(&hi, rgba(0xFF_F8_D2, 165), 1.3, t);
    }
    if let Some(caret) = line((x, CARET_TOP_Y), (x, CARET_BOT_Y)) {
        cv.stroke(&caret, rgba(0x5E_37_08, 225), 1.5, t);
    }
}

/// 新字砸入铭牌时的金色光环、四角星火花与飞溅金色碎屑粒子。
fn draw_engrave_sparks(cv: &mut Canvas, heart: (f32, f32), engrave: f32, t: Transform) {
    let fade = ((1.0 - engrave) * 255.0).clamp(0.0, 255.0) as u8;
    if let Some(ring) = circle(heart, 3.0 + 13.5 * engrave) {
        cv.stroke(&ring, rgba(0xFF_F2_A6, (fade as f32 * 0.72) as u8), 1.8, t);
    }
    for n in 0..4 {
        let angle = (n as f32 + 0.25) * TAU / 4.0;
        let dist = 5.0 + 15.0 * engrave;
        let sx = heart.0 + angle.cos() * dist;
        let sy = heart.1 + angle.sin() * dist;
        if let Some(star) = four_point_star(sx, sy, 3.3 * (1.0 - engrave), 0.35) {
            cv.fill(&star, rgba(0xFF_F2_A0, fade), t);
        }
    }
    // 6 粒确定性金色刻刀碎屑沿抛物线迸溅
    for i in 0..6 {
        let angle = (i as f32 + 0.15) * TAU / 6.0 - 0.35;
        let speed = 13.0 + (i % 3) as f32 * 4.5;
        let px = heart.0 + angle.cos() * speed * engrave;
        let py = heart.1 + angle.sin() * speed * engrave + 7.5 * engrave * engrave;
        let r = (1.65 - 0.85 * engrave).max(0.55);
        if let Some(chip) = canvas::oval(px - r * 1.35, py - r * 0.7, px + r * 1.35, py + r * 0.7) {
            let col = if i % 2 == 0 {
                rgba(0xFF_E2_68, fade)
            } else {
                rgba(0xFF_F7_C2, fade)
            };
            cv.fill(&chip, col, t);
        }
    }
}

/// 退格抹掉末尾字符时扬起的金属屑与轻拭微光（确定性时间参数 `erase: 0..1`）。
fn draw_erase_shavings(cv: &mut Canvas, origin: (f32, f32), erase: f32, t: Transform) {
    let fade = ((1.0 - erase) * 240.0).clamp(0.0, 240.0) as u8;
    if fade <= 4 {
        return;
    }
    // 轻拭划痕高光
    if let Some(swish) = line(
        (origin.0 - 5.0 * (1.0 - erase), origin.1 - 4.0),
        (origin.0 + 4.0 + 6.0 * erase, origin.1 + 4.0),
    ) {
        cv.stroke(&swish, rgba(0xFF_F4_C8, (fade as f32 * 0.55) as u8), 1.6, t);
    }
    // 6 片细小金属屑向右上方轻扬后受重力散落
    let specs: [(f32, f32, f32); 6] = [
        (8.0, -10.5, 1.7),
        (14.0, -7.0, 1.4),
        (5.0, -14.0, 1.3),
        (-4.5, -9.5, 1.5),
        (11.5, -3.5, 1.2),
        (-1.5, -12.0, 1.1),
    ];
    for (idx, (vx, vy, size)) in specs.into_iter().enumerate() {
        let px = origin.0 + vx * erase;
        let py = origin.1 + vy * erase + 12.0 * erase * erase;
        let s = size * (1.0 - 0.35 * erase);
        let mut pb = PathBuilder::new();
        pb.move_to(px - s * 1.2, py);
        pb.line_to(px, py - s * 0.75);
        pb.line_to(px + s * 1.2, py + s * 0.25);
        pb.line_to(px - s * 0.2, py + s * 0.85);
        pb.close();
        if let Some(flake) = pb.finish() {
            let col = if idx % 2 == 0 {
                rgba(0xF6_E3_A8, fade)
            } else {
                rgba(0xD8_C4_96, fade)
            };
            cv.fill(&flake, col, t);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn render_tag(tag: Tag, name: &str, font: Option<&Font>) -> crate::frame::Frame {
        let mut cv = Canvas::new(192, 192, 1.0).unwrap();
        let look = Look::orange();
        draw_tag(&mut cv, &look, tag, name, font, (96.0, 96.0)).unwrap();
        cv.into_frame()
    }

    #[test]
    fn caret_sits_strictly_above_baseline_groove_and_blinks_when_empty_or_named() {
        const { assert!(CARET_BOT_Y < GROOVE_Y - 1.5) };
        // 空名时光标闪烁应产生可见差异
        let empty_on = render_tag(
            Tag {
                caret_on: true,
                ..Tag::default()
            },
            "",
            None,
        );
        let empty_off = render_tag(
            Tag {
                caret_on: false,
                ..Tag::default()
            },
            "",
            None,
        );
        assert_ne!(
            empty_on.rgba, empty_off.rgba,
            "空名时光标应随 caret_on 闪动"
        );

        let Ok(font) = Font::load_system() else {
            return;
        };
        // 有字时光标仍应在末尾持续闪动
        let named_on = render_tag(
            Tag {
                caret_on: true,
                ..Tag::default()
            },
            "团子",
            Some(&font),
        );
        let named_off = render_tag(
            Tag {
                caret_on: false,
                ..Tag::default()
            },
            "团子",
            Some(&font),
        );
        assert_ne!(named_on.rgba, named_off.rgba, "有字时光标应尾随字符闪动");
    }

    #[test]
    fn punctuation_and_mixed_names_stay_inside_plate_bounds() {
        let Ok(font) = Font::load_system() else {
            return;
        };
        let blank = render_tag(
            Tag {
                caret_on: false,
                ..Tag::default()
            },
            "",
            None,
        );
        let (l, t, r, b) = blank.opaque_bounds().unwrap();
        for sample in ["团·子-!?", "小橘_01。", "Cat,喵~", "一二三四五六七八"] {
            let f = render_tag(Tag::default(), sample, Some(&font));
            let (nl, nt, nr, nb) = f.opaque_bounds().unwrap();
            assert!(
                nl >= l && nt >= t && nr <= r && nb <= b,
                "{sample} 越界：({nl},{nt},{nr},{nb}) vs ({l},{t},{r},{b})"
            );
            assert_ne!(f.rgba, blank.rgba, "{sample} 应清晰刻在铭牌上");
        }
    }
}
