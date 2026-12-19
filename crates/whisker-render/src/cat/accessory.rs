//! 纯向量程序化猫猫小配饰与季节头饰绘制（ID-63）：酒红蝴蝶结领结、暖冬针织围巾、夏日编织草帽与耳侧奶油金星光发夹。

use std::f32::consts::PI;

use tiny_skia::{Path, PathBuilder, Transform};
use whisker_core::rig::RigPose;

use crate::canvas::{self, Canvas};

use super::{Look, rgb, rgba};

/// 猫猫可佩戴的程序化小配饰 / 季节头饰类型（默认 `None` 不改变既有外观）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AccessoryKind {
    /// 不佩戴额外配饰。
    #[default]
    None,
    /// 温润酒红小蝴蝶结领结（贴合颈部）。
    Bowtie,
    /// 暖冬针织小围巾（贴合颈部并垂落流苏尾端）。
    Scarf,
    /// 夏日编织小草帽（贴合双耳间头顶并随歪头微动）。
    StrawHat,
    /// 耳侧奶油金小星星发夹（别于耳根额侧并随左右朝向自然镜像）。
    StarClip,
}

/// 全部配饰枚举表（供 CLI 校验与遍历测试共用）。
pub const ACCESSORIES: [AccessoryKind; 5] = [
    AccessoryKind::None,
    AccessoryKind::Bowtie,
    AccessoryKind::Scarf,
    AccessoryKind::StrawHat,
    AccessoryKind::StarClip,
];

impl AccessoryKind {
    /// 从配置或命令行字符串解析配饰类型（忽略前后空白与大小写，兼容连字符与下划线）。
    pub fn parse_str(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "" | "none" => Some(Self::None),
            "bowtie" => Some(Self::Bowtie),
            "scarf" => Some(Self::Scarf),
            "straw-hat" | "straw_hat" | "strawhat" => Some(Self::StrawHat),
            "star-clip" | "star_clip" | "starclip" => Some(Self::StarClip),
            _ => None,
        }
    }

    /// 规范化稳定标识字符串（用于 CLI、设置与日志）。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Bowtie => "bowtie",
            Self::Scarf => "scarf",
            Self::StrawHat => "straw-hat",
            Self::StarClip => "star-clip",
        }
    }

    /// 面向用户的中文配饰名称。
    pub const fn label_zh(self) -> &'static str {
        match self {
            Self::None => "无配饰",
            Self::Bowtie => "酒红领结",
            Self::Scarf => "暖冬围巾",
            Self::StrawHat => "夏日草帽",
            Self::StarClip => "星光发夹",
        }
    }
}

/// 绘制颈部配饰（领结、围巾），在躯干与项圈之后、头部之前绘制，自然贴合颈胸交界。
pub(super) fn draw_neck_accessory(cv: &mut Canvas, rig: &RigPose, look: &Look, body_t: Transform) {
    if !matches!(look.accessory, AccessoryKind::Bowtie | AccessoryKind::Scarf) {
        return;
    }
    if !rig_coords_finite(rig) || !transform_finite(body_t) {
        return;
    }
    let lie = if rig.lie_blend.is_finite() {
        rig.lie_blend.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let nx = rig.neck[0] * 0.42 + rig.head[0] * 0.58;
    let ny = rig.head[1] + 32.0 - 1.5 * lie;
    let tilt = (rig.head_tilt * 0.25).clamp(-12.0, 12.0);
    let neck_t = canvas::rotate_about((nx, ny), tilt).post_concat(body_t);
    match look.accessory {
        AccessoryKind::Bowtie => draw_bowtie(cv, (nx, ny), look, neck_t),
        AccessoryKind::Scarf => draw_scarf(cv, (nx, ny), lie, look, neck_t),
        _ => {}
    }
}

/// 绘制头部/耳侧配饰（草帽、星星发夹），直接复用 `head_t` 跟随头部平移、歪头、缩放与左右镜像。
pub(super) fn draw_head_accessory(cv: &mut Canvas, rig: &RigPose, look: &Look, head_t: Transform) {
    if !matches!(
        look.accessory,
        AccessoryKind::StrawHat | AccessoryKind::StarClip
    ) {
        return;
    }
    if !rig_coords_finite(rig) || !transform_finite(head_t) {
        return;
    }
    match look.accessory {
        AccessoryKind::StrawHat => draw_straw_hat(cv, look, head_t),
        AccessoryKind::StarClip => draw_star_clip(cv, look, head_t),
        _ => {}
    }
}

fn rig_coords_finite(rig: &RigPose) -> bool {
    rig.head[0].is_finite()
        && rig.head[1].is_finite()
        && rig.neck[0].is_finite()
        && rig.neck[1].is_finite()
        && rig.head_tilt.is_finite()
}

fn transform_finite(t: Transform) -> bool {
    t.sx.is_finite()
        && t.kx.is_finite()
        && t.ky.is_finite()
        && t.sy.is_finite()
        && t.tx.is_finite()
        && t.ty.is_finite()
}

/// 温润酒红小蝴蝶结领结：弧形细丝带 + 饱满左右折翼 + 暖金点缀结心。
fn draw_bowtie(cv: &mut Canvas, anchor: (f32, f32), look: &Look, t: Transform) {
    let (nx, ny) = anchor;
    let wine = rgb(0x9E_2A_3B);
    let wine_deep = rgb(0x70_1A_28);
    let wine_hi = rgb(0xCF_5A_6B);
    let gold_pin = rgb(0xF6_D4_84);

    // 颈部细丝带
    let mut band = PathBuilder::new();
    band.move_to(nx - 20.5, ny - 3.5);
    band.quad_to(nx, ny + 7.5, nx + 20.5, ny - 3.5);
    if let Some(band) = band.finish() {
        cv.stroke(&band, look.outline, 7.6, t);
        cv.stroke(&band, wine_deep, 3.8, t);
    }

    // 蝴蝶结本体（位于下巴正下方胸口，清晰不被遮挡）
    let cx = nx + 1.5;
    let cy = ny + 8.0;
    let wing_l = bow_wing_path(cx, cy, -1.0);
    let wing_r = bow_wing_path(cx, cy, 1.0);
    let knot = canvas::oval(cx - 4.4, cy - 4.2, cx + 4.4, cy + 4.2);
    if let (Some(l), Some(r), Some(k)) = (&wing_l, &wing_r, &knot) {
        cv.outlined_union(&[l, r, k], wine, look.outline, 2.0, t);
    }

    // 丝绒褶皱暗线与柔和高光
    for dir in [-1.0f32, 1.0] {
        let mut fold = PathBuilder::new();
        fold.move_to(cx + dir * 4.0, cy);
        fold.quad_to(cx + dir * 8.5, cy + 1.2, cx + dir * 12.0, cy + 0.4);
        if let Some(fold) = fold.finish() {
            cv.stroke(&fold, wine_deep, 1.5, t);
        }
        if let Some(hi) = canvas::oval(
            cx + dir * 8.5 - 3.2,
            cy - 4.4,
            cx + dir * 8.5 + 3.2,
            cy - 1.6,
        ) {
            cv.fill(&hi, with_alpha_u8(wine_hi, 175), t);
        }
    }
    if let Some(knot_inner) = canvas::oval(cx - 3.2, cy - 3.0, cx + 3.2, cy + 3.0) {
        cv.fill(&knot_inner, wine_hi, t);
    }
    if let Some(pin) = PathBuilder::from_circle(cx, cy - 0.5, 1.5) {
        cv.fill(&pin, gold_pin, t);
    }
}

fn bow_wing_path(cx: f32, cy: f32, dir: f32) -> Option<Path> {
    let mut pb = PathBuilder::new();
    pb.move_to(cx + dir * 2.2, cy - 2.0);
    pb.cubic_to(
        cx + dir * 9.5,
        cy - 9.2,
        cx + dir * 17.5,
        cy - 6.8,
        cx + dir * 16.5,
        cy,
    );
    pb.cubic_to(
        cx + dir * 17.5,
        cy + 6.8,
        cx + dir * 9.5,
        cy + 9.2,
        cx + dir * 2.2,
        cy + 2.0,
    );
    pb.close();
    pb.finish()
}

/// 暖冬针织小围巾：蓬松绕颈卷 + 奶白条纹 + 垂落尾端与三缕小流苏（趴卧/蜷睡时自动收短避免探出腹底）。
fn draw_scarf(cv: &mut Canvas, anchor: (f32, f32), lie_blend: f32, look: &Look, t: Transform) {
    let (nx, ny) = anchor;
    let red = rgb(0xC9_4A_3E);
    let red_deep = rgb(0x96_2E_26);
    let cream = rgb(0xF7_EA_D6);
    let cream_shadow = rgb(0xDF_CC_B2);
    let tail_scale = 1.0 - 0.36 * lie_blend;

    // 1. 垂落围巾尾端（先画，自然压在绕颈主卷下方）
    let tx = nx + 10.0;
    let ty = ny + 6.0;
    let mut tail = PathBuilder::new();
    tail.move_to(tx - 5.5, ty);
    tail.quad_to(
        tx - 6.5,
        ty + 11.5 * tail_scale,
        tx - 4.0,
        ty + 21.5 * tail_scale,
    );
    tail.line_to(tx + 7.2, ty + 20.5 * tail_scale);
    tail.quad_to(tx + 7.6, ty + 10.5 * tail_scale, tx + 5.8, ty);
    tail.close();
    if let Some(tail_path) = tail.finish() {
        cv.outlined(&tail_path, red, look.outline, 2.0, t);
        // 尾端两道奶白针织横条
        cv.clipped(&tail_path, t, |layer| {
            for dy in [12.5 * tail_scale, 16.5 * tail_scale] {
                let mut bar = PathBuilder::new();
                bar.move_to(tx - 8.0, ty + dy);
                bar.line_to(tx + 9.0, ty + dy - 0.6);
                if let Some(bar) = bar.finish() {
                    layer.stroke(&bar, cream, 2.2, Transform::identity());
                }
            }
        });
    }
    // 三缕流苏
    for dx in [-2.2f32, 1.5, 5.2] {
        let mut fr = PathBuilder::new();
        fr.move_to(tx + dx, ty + 21.2 * tail_scale);
        fr.line_to(
            tx + dx + 0.5,
            ty + (21.2 + 4.3 * (1.0 - 0.25 * lie_blend)) * tail_scale,
        );
        if let Some(fr) = fr.finish() {
            cv.stroke(&fr, look.outline, 3.0, t);
            cv.stroke(&fr, cream_shadow, 1.4, t);
        }
    }

    // 2. 绕颈主围巾卷（饱满弧形）
    let mut wrap = PathBuilder::new();
    wrap.move_to(nx - 23.0, ny - 2.0);
    wrap.quad_to(nx, ny + 6.0, nx + 23.0, ny - 2.0);
    wrap.cubic_to(
        nx + 26.5,
        ny + 3.0,
        nx + 23.5,
        ny + 11.5,
        nx + 18.0,
        ny + 12.2,
    );
    wrap.quad_to(nx, ny + 17.5, nx - 18.0, ny + 12.2);
    wrap.cubic_to(
        nx - 23.5,
        ny + 11.5,
        nx - 26.5,
        ny + 3.0,
        nx - 23.0,
        ny - 2.0,
    );
    wrap.close();
    if let Some(wrap_path) = wrap.finish() {
        cv.outlined(&wrap_path, red, look.outline, 2.1, t);
        cv.clipped(&wrap_path, t, |layer| {
            // 针织斜向罗纹与奶白装饰条
            for (ox, color, width) in [
                (-12.0f32, cream, 3.0),
                (-6.5, red_deep, 1.5),
                (1.0, red_deep, 1.5),
                (8.5, cream, 3.0),
                (15.0, red_deep, 1.5),
            ] {
                let mut rib = PathBuilder::new();
                rib.move_to(nx + ox - 1.5, ny - 3.0);
                rib.quad_to(nx + ox + 1.5, ny + 6.5, nx + ox - 0.8, ny + 17.0);
                if let Some(rib) = rib.finish() {
                    layer.stroke(&rib, color, width, Transform::identity());
                }
            }
        });
    }
}

/// 夏日编织小草帽：俏皮斜戴在双耳之间的额顶，保留双耳轮廓并带珊瑚红帽带。
fn draw_straw_hat(cv: &mut Canvas, look: &Look, head_t: Transform) {
    let straw = rgb(0xF0_CA_7A);
    let straw_hi = rgb(0xFB_E6_AC);
    let straw_weave = rgb(0xC6_97_46);
    let ribbon = rgb(0xD8_5B_4E);
    let ribbon_deep = rgb(0xA4_37_2D);

    let cx = 128.0;
    let cy = 33.0;
    let hat_t = canvas::rotate_about((cx, cy), -6.5).post_concat(head_t);

    // 1. 帽檐椭圆
    if let Some(brim) = canvas::oval(cx - 21.5, cy - 5.2, cx + 21.5, cy + 5.8) {
        cv.outlined(&brim, straw, look.outline, 2.0, hat_t);
        if let Some(brim_hi) = canvas::oval(cx - 16.5, cy - 3.2, cx + 16.5, cy + 2.4) {
            cv.stroke(&brim_hi, rgba(0xC6_97_46, 120), 1.1, hat_t);
        }
    }

    // 2. 草帽圆顶（保持最高点在 y ≈ 15，绝不裁切 192×192 上沿）
    let mut crown = PathBuilder::new();
    crown.move_to(cx - 13.5, cy + 0.8);
    crown.cubic_to(cx - 13.0, cy - 12.5, cx - 7.5, cy - 17.5, cx, cy - 17.5);
    crown.cubic_to(
        cx + 7.5,
        cy - 17.5,
        cx + 13.0,
        cy - 12.5,
        cx + 13.5,
        cy + 0.8,
    );
    crown.quad_to(cx, cy + 3.4, cx - 13.5, cy + 0.8);
    crown.close();
    if let Some(crown_path) = crown.finish() {
        cv.outlined(&crown_path, straw, look.outline, 2.0, hat_t);
        cv.clipped(&crown_path, hat_t, |layer| {
            // 编织横纹与柔和高光
            for dy in [-12.5f32, -8.5, -4.5] {
                let mut line = PathBuilder::new();
                line.move_to(cx - 14.0, cy + dy);
                line.quad_to(cx, cy + dy + 2.0, cx + 14.0, cy + dy);
                if let Some(line) = line.finish() {
                    layer.stroke(
                        &line,
                        with_alpha_u8(straw_weave, 130),
                        1.1,
                        Transform::identity(),
                    );
                }
            }
            if let Some(hi) = canvas::oval(cx - 8.5, cy - 14.8, cx + 1.5, cy - 9.2) {
                layer.fill(&hi, with_alpha_u8(straw_hi, 175), Transform::identity());
            }
            // 珊瑚红帽带
            let mut band = PathBuilder::new();
            band.move_to(cx - 14.5, cy - 2.6);
            band.quad_to(cx, cy + 0.6, cx + 14.5, cy - 2.6);
            band.line_to(cx + 14.5, cy + 1.8);
            band.quad_to(cx, cy + 4.8, cx - 14.5, cy + 1.8);
            band.close();
            if let Some(band) = band.finish() {
                layer.fill(&band, ribbon, Transform::identity());
                layer.stroke(&band, ribbon_deep, 1.0, Transform::identity());
            }
        });
    }

    // 3. 帽带一侧小蝴蝶结装饰
    let kx = cx + 11.2;
    let ky = cy - 0.8;
    if let Some(dot) = PathBuilder::from_circle(kx, ky, 2.4) {
        cv.outlined(&dot, ribbon, look.outline, 1.5, hat_t);
    }
}

/// 耳侧奶油金小星星发夹：斜别于前耳根额侧，自带金属发卡与暖光星芒。
fn draw_star_clip(cv: &mut Canvas, look: &Look, head_t: Transform) {
    let gold = rgb(0xFF_DF_74);
    let gold_hi = rgb(0xFF_F6_CA);
    let bronze = rgb(0xC9_90_36);
    let cx = 146.5;
    let cy = 38.5;
    let clip_t = canvas::rotate_about((cx, cy), 18.0).post_concat(head_t);

    // 金属小发夹底座
    let mut pin = PathBuilder::new();
    pin.move_to(cx - 10.5, cy + 1.2);
    pin.line_to(cx + 6.0, cy + 1.2);
    if let Some(pin) = pin.finish() {
        cv.stroke(&pin, look.outline, 4.4, clip_t);
        cv.stroke(&pin, bronze, 2.0, clip_t);
    }

    // 饱满五角星主体
    if let Some(star) = star_path(cx, cy, 8.2, 4.1) {
        cv.outlined(&star, gold, look.outline, 1.8, clip_t);
    }
    if let Some(core) = PathBuilder::from_circle(cx - 1.1, cy - 1.2, 2.4) {
        cv.fill(&core, gold_hi, clip_t);
    }
    // 邻近小星光点
    if let Some(spark) = PathBuilder::from_circle(cx + 9.2, cy - 5.2, 1.5) {
        cv.fill(&spark, gold_hi, clip_t);
    }
}

fn star_path(cx: f32, cy: f32, outer_r: f32, inner_r: f32) -> Option<Path> {
    let mut pb = PathBuilder::new();
    for i in 0..10 {
        let angle = -PI * 0.5 + (i as f32) * (PI / 5.0);
        let r = if i % 2 == 0 { outer_r } else { inner_r };
        let x = cx + angle.cos() * r;
        let y = cy + angle.sin() * r;
        if i == 0 {
            pb.move_to(x, y);
        } else {
            pb.line_to(x, y);
        }
    }
    pb.close();
    pb.finish()
}

fn with_alpha_u8(color: tiny_skia::Color, alpha: u8) -> tiny_skia::Color {
    super::with_alpha(color, alpha)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cat::{CANVAS, render_rig};
    use crate::sticker::{DEFAULT_STICKER_SCALE, render_transparent_sticker};
    use whisker_core::pose::{BodyMode, Emotion, Pose};

    #[test]
    fn accessory_kind_parses_and_roundtrips_with_chinese_labels() {
        for kind in ACCESSORIES {
            assert_eq!(AccessoryKind::parse_str(kind.as_str()), Some(kind));
            assert!(!kind.label_zh().is_empty());
        }
        assert_eq!(
            AccessoryKind::parse_str("  STAR_CLIP "),
            Some(AccessoryKind::StarClip)
        );
        assert_eq!(
            AccessoryKind::parse_str("strawhat"),
            Some(AccessoryKind::StrawHat)
        );
        assert_eq!(AccessoryKind::parse_str(""), Some(AccessoryKind::None));
        assert_eq!(AccessoryKind::parse_str("crown"), None);
    }

    #[test]
    fn all_accessories_render_unclipped_and_compatible_with_sticker_and_flip() {
        let base_look = Look::orange();
        let sit_pose = Pose {
            mode: BodyMode::Sit,
            emotion: Emotion::Happy,
            head_tilt: 8.0,
            ..Pose::default()
        };
        let rig_right = RigPose::from_pose(&sit_pose);
        let base_rgba = render_rig(&rig_right, &base_look, 1.0).unwrap().rgba;

        let mut flip_pose = sit_pose;
        flip_pose.flip = true;
        let rig_left = RigPose::from_pose(&flip_pose);

        for kind in [
            AccessoryKind::Bowtie,
            AccessoryKind::Scarf,
            AccessoryKind::StrawHat,
            AccessoryKind::StarClip,
        ] {
            let look = base_look.with_accessory(kind);
            let frame_r = render_rig(&rig_right, &look, 1.0).unwrap();
            let diag_r = frame_r.diagnostics();
            assert!(
                !diag_r.empty && !diag_r.is_clipped,
                "{kind:?} 右朝裁切: {diag_r:?}"
            );
            assert_ne!(frame_r.rgba, base_rgba, "{kind:?} 应产生可见差异");

            let frame_l = render_rig(&rig_left, &look, 1.0).unwrap();
            let diag_l = frame_l.diagnostics();
            assert!(
                !diag_l.empty && !diag_l.is_clipped,
                "{kind:?} 左朝裁切: {diag_l:?}"
            );
            assert_ne!(frame_l.rgba, frame_r.rgba, "{kind:?} 朝左应镜像");

            let sticker =
                render_transparent_sticker(&rig_right, &look, DEFAULT_STICKER_SCALE).unwrap();
            let s_diag = sticker.diagnostics();
            assert!(
                !s_diag.empty && !s_diag.is_clipped,
                "{kind:?} 贴纸裁切: {s_diag:?}"
            );
        }
    }

    #[test]
    fn non_finite_rig_and_transform_guards_never_panic() {
        let mut cv = Canvas::new(CANVAS, CANVAS, 1.0).unwrap();
        let bad_rig = RigPose {
            head: [f32::NAN, f32::INFINITY],
            neck: [f32::NEG_INFINITY, 0.0],
            ..RigPose::default()
        };
        let bad_t = Transform::from_translate(f32::NAN, 0.0);
        for kind in ACCESSORIES {
            let look = Look::orange().with_accessory(kind);
            draw_neck_accessory(&mut cv, &bad_rig, &look, Transform::identity());
            draw_head_accessory(&mut cv, &bad_rig, &look, Transform::identity());
            draw_neck_accessory(&mut cv, &RigPose::default(), &look, bad_t);
            draw_head_accessory(&mut cv, &RigPose::default(), &look, bad_t);
        }
        assert!(cv.into_frame().opaque_bounds().is_none());
    }
}
