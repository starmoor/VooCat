//! 陪伴里程碑五档迷你徽章矢量原语（ID-78/ID-88）：纯几何与预乘 Alpha 安全，为初见至长久陪伴提供轮廓与配色均可区分的暖色徽章与微星点缀。

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use tiny_skia::{Path, PathBuilder, Transform};

use crate::canvas::Canvas;

use super::super::rgba;

/// 五档陪伴里程碑徽章等级。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MilestoneBadgeTier {
    /// 初见萌芽：柔绿圆润徽章。
    Seed,
    /// 渐熟相伴：暖桃花瓣徽章。
    Sprout,
    /// 默契搭档：琥珀金盾牌徽章。
    Companion,
    /// 知心好友：莓果粉棱镜徽章。
    Confidant,
    /// 长久守护：星空蓝金光芒徽章。
    Forever,
}

impl MilestoneBadgeTier {
    /// 全部五档徽章（按陪伴阶段从低到高排序）。
    pub const ALL: [Self; 5] = [
        Self::Seed,
        Self::Sprout,
        Self::Companion,
        Self::Confidant,
        Self::Forever,
    ];
}

/// 陪伴里程碑迷你徽章绘制参数。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MilestoneBadgeSpec {
    /// 徽章档位。
    pub tier: MilestoneBadgeTier,
    /// 缩放倍率（基准外接半径约 `11.0` 逻辑像素；须为有限正数）。
    pub scale: f32,
    /// 整体透明度 `0.0..=1.0`（`<= 0.0` 或非有限值时安全 no-op）。
    pub opacity: f32,
}

impl MilestoneBadgeSpec {
    /// 以默认 `scale = 1.0`、`opacity = 1.0` 构造指定档位徽章规格。
    pub const fn new(tier: MilestoneBadgeTier) -> Self {
        Self {
            tier,
            scale: 1.0,
            opacity: 1.0,
        }
    }

    /// 设置缩放倍率。
    pub const fn with_scale(mut self, scale: f32) -> Self {
        self.scale = scale;
        self
    }

    /// 设置整体透明度。
    pub const fn with_opacity(mut self, opacity: f32) -> Self {
        self.opacity = opacity;
        self
    }
}

struct BadgePalette {
    outer: u32,
    inner: u32,
    highlight: u32,
    rim: u32,
    star: u32,
    star_count: usize,
}

const fn palette_for(tier: MilestoneBadgeTier) -> BadgePalette {
    match tier {
        MilestoneBadgeTier::Seed => BadgePalette {
            outer: 0x8C_C7_97,
            inner: 0xB8_E2_BF,
            highlight: 0xE6_F8_E9,
            rim: 0x4E_7A_58,
            star: 0xFF_F4_C8,
            star_count: 1,
        },
        MilestoneBadgeTier::Sprout => BadgePalette {
            outer: 0xF4_A9_8C,
            inner: 0xFB_CC_B8,
            highlight: 0xFF_EC_E2,
            rim: 0x9C_5C_44,
            star: 0xFF_EE_B0,
            star_count: 2,
        },
        MilestoneBadgeTier::Companion => BadgePalette {
            outer: 0xF4_C6_5E,
            inner: 0xFC_DE_92,
            highlight: 0xFF_F5_D4,
            rim: 0x96_69_20,
            star: 0xFF_FA_E0,
            star_count: 3,
        },
        MilestoneBadgeTier::Confidant => BadgePalette {
            outer: 0xEA_8F_B0,
            inner: 0xF6_BD_D1,
            highlight: 0xFF_E6_EF,
            rim: 0x8A_3F_5B,
            star: 0xFF_E4_9A,
            star_count: 4,
        },
        MilestoneBadgeTier::Forever => BadgePalette {
            outer: 0xF4_C9_60,
            inner: 0x4F_6E_9C,
            highlight: 0xDC_E8_FF,
            rim: 0x2F_44_66,
            star: 0xFF_F2_B8,
            star_count: 5,
        },
    }
}

/// 在 `anchor` 处绘制五档陪伴里程碑迷你徽章；参数非有限或缩放/透明度非正时安全返回 `false`。
pub fn draw_milestone_badge(cv: &mut Canvas, spec: MilestoneBadgeSpec, anchor: (f32, f32)) -> bool {
    if !spec.scale.is_finite()
        || !spec.opacity.is_finite()
        || !anchor.0.is_finite()
        || !anchor.1.is_finite()
        || spec.scale <= 0.0
        || spec.opacity <= 0.0
    {
        return false;
    }

    let s = spec.scale.clamp(0.01, 3.0);
    let a = spec.opacity.clamp(0.0, 1.0);
    let pal = palette_for(spec.tier);
    let t = Transform::from_scale(s, s).post_translate(anchor.0, anchor.1);

    // 1. 柔和接触投影，保证浅色/深色桌面都清晰可读
    if let Some(shadow) = PathBuilder::from_circle(0.0, 1.4, 10.6) {
        cv.fill(&shadow, rgba(0x3B_2C_22, (72.0 * a) as u8), t);
    }

    // 2. 分档特征外轮廓
    if let Some(outer) = outer_silhouette(spec.tier) {
        cv.fill(&outer, rgba(pal.outer, (242.0 * a) as u8), t);
        cv.stroke(&outer, rgba(pal.rim, (230.0 * a) as u8), 1.45, t);
    }

    // 3. 内圈饰面与左上高光
    if let Some(inner) = PathBuilder::from_circle(0.0, 0.0, 6.9) {
        cv.fill(&inner, rgba(pal.inner, (238.0 * a) as u8), t);
    }
    if let Some(hi) = PathBuilder::from_circle(-2.2, -2.5, 2.2) {
        cv.fill(&hi, rgba(pal.highlight, (165.0 * a) as u8), t);
    }

    // 4. 中央微 emblem 几何装饰
    draw_center_emblem(cv, spec.tier, &pal, a, t);

    // 5. 精致绕环微星点缀（数量随档位递增）
    for i in 0..pal.star_count {
        let ang = -FRAC_PI_2 + (i as f32 / pal.star_count as f32) * TAU * 0.82 - 0.18;
        let dist = 12.6 + (i % 2) as f32 * 1.4;
        let sx = ang.cos() * dist;
        let sy = ang.sin() * dist;
        let outer_r = if i == 0 { 2.5 } else { 1.85 };
        if let Some(star) = sparkle_path(sx, sy, outer_r, outer_r * 0.34) {
            cv.fill(&star, rgba(pal.star, (235.0 * a) as u8), t);
            cv.stroke(&star, rgba(pal.rim, (120.0 * a) as u8), 0.55, t);
        }
    }

    true
}

fn outer_silhouette(tier: MilestoneBadgeTier) -> Option<Path> {
    match tier {
        MilestoneBadgeTier::Seed => PathBuilder::from_circle(0.0, 0.0, 9.8),
        MilestoneBadgeTier::Sprout => scalloped_path(6, 10.6, 8.2),
        MilestoneBadgeTier::Companion => shield_path(),
        MilestoneBadgeTier::Confidant => diamond_crest_path(),
        MilestoneBadgeTier::Forever => scalloped_path(10, 11.2, 8.8),
    }
}

fn scalloped_path(lobes: usize, outer_r: f32, inner_r: f32) -> Option<Path> {
    let steps = lobes * 2;
    let mut pb = PathBuilder::new();
    for i in 0..steps {
        let ang = -FRAC_PI_2 + (i as f32 / steps as f32) * TAU;
        let r = if i % 2 == 0 { outer_r } else { inner_r };
        let px = ang.cos() * r;
        let py = ang.sin() * r;
        if i == 0 {
            pb.move_to(px, py);
        } else {
            let prev = -FRAC_PI_2 + ((i as f32 - 0.5) / steps as f32) * TAU;
            let ctrl_r = (outer_r + inner_r) * 0.54;
            pb.quad_to(prev.cos() * ctrl_r, prev.sin() * ctrl_r, px, py);
        }
    }
    pb.close();
    pb.finish()
}

fn shield_path() -> Option<Path> {
    let mut pb = PathBuilder::new();
    pb.move_to(0.0, -10.4);
    pb.line_to(8.8, -6.2);
    pb.quad_to(9.8, 3.0, 0.0, 10.8);
    pb.quad_to(-9.8, 3.0, -8.8, -6.2);
    pb.close();
    pb.finish()
}

fn diamond_crest_path() -> Option<Path> {
    let mut pb = PathBuilder::new();
    pb.move_to(0.0, -11.0);
    pb.quad_to(5.4, -5.6, 10.6, 0.0);
    pb.quad_to(5.4, 5.6, 0.0, 11.0);
    pb.quad_to(-5.4, 5.6, -10.6, 0.0);
    pb.quad_to(-5.4, -5.6, 0.0, -11.0);
    pb.close();
    pb.finish()
}

fn draw_center_emblem(
    cv: &mut Canvas,
    tier: MilestoneBadgeTier,
    pal: &BadgePalette,
    a: f32,
    t: Transform,
) {
    match tier {
        MilestoneBadgeTier::Seed => {
            if let Some(dot) = PathBuilder::from_circle(0.0, 0.4, 2.5) {
                cv.fill(&dot, rgba(pal.rim, (185.0 * a) as u8), t);
            }
        }
        MilestoneBadgeTier::Sprout => {
            if let Some(stem) = PathBuilder::from_circle(0.0, -0.5, 2.0) {
                cv.fill(&stem, rgba(pal.highlight, (235.0 * a) as u8), t);
            }
            for side in [-1.0f32, 1.0] {
                if let Some(leaf) = PathBuilder::from_circle(side * 2.5, 1.1, 1.6) {
                    cv.fill(&leaf, rgba(pal.rim, (165.0 * a) as u8), t);
                }
            }
        }
        MilestoneBadgeTier::Companion => {
            let mut tri = PathBuilder::new();
            tri.move_to(0.0, -4.2);
            tri.line_to(3.8, 2.6);
            tri.line_to(-3.8, 2.6);
            tri.close();
            if let Some(p) = tri.finish() {
                cv.fill(&p, rgba(pal.highlight, (235.0 * a) as u8), t);
                cv.stroke(&p, rgba(pal.rim, (185.0 * a) as u8), 0.9, t);
            }
        }
        MilestoneBadgeTier::Confidant => {
            if let Some(star) = sparkle_path(0.0, 0.0, 4.6, 1.6) {
                cv.fill(&star, rgba(pal.highlight, (240.0 * a) as u8), t);
                cv.stroke(&star, rgba(pal.rim, (180.0 * a) as u8), 0.85, t);
            }
        }
        MilestoneBadgeTier::Forever => {
            // 星空蓝金中央双层星芒与细金环
            let mut ring = PathBuilder::new();
            for i in 0..=24 {
                let ang = (i as f32 / 24.0) * PI * 2.0;
                let (px, py) = (ang.cos() * 6.9, ang.sin() * 6.9);
                if i == 0 {
                    ring.move_to(px, py);
                } else {
                    ring.line_to(px, py);
                }
            }
            if let Some(r) = ring.finish() {
                cv.stroke(&r, rgba(pal.outer, (220.0 * a) as u8), 0.95, t);
            }
            if let Some(star) = sparkle_path(0.0, 0.0, 5.2, 1.65) {
                cv.fill(&star, rgba(pal.star, (245.0 * a) as u8), t);
            }
        }
    }
}

fn sparkle_path(cx: f32, cy: f32, outer: f32, inner: f32) -> Option<Path> {
    let mut pb = PathBuilder::new();
    pb.move_to(cx, cy - outer);
    pb.line_to(cx + inner, cy - inner);
    pb.line_to(cx + outer, cy);
    pb.line_to(cx + inner, cy + inner);
    pb.line_to(cx, cy + outer);
    pb.line_to(cx - inner, cy + inner);
    pb.line_to(cx - outer, cy);
    pb.line_to(cx - inner, cy - inner);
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
    fn milestone_badge_guards_non_positive_and_non_finite_inputs() {
        let cases = [
            (
                MilestoneBadgeSpec::new(MilestoneBadgeTier::Seed).with_opacity(0.0),
                (48.0, 48.0),
            ),
            (
                MilestoneBadgeSpec::new(MilestoneBadgeTier::Sprout).with_scale(0.0),
                (48.0, 48.0),
            ),
            (
                MilestoneBadgeSpec::new(MilestoneBadgeTier::Companion).with_opacity(-0.2),
                (48.0, 48.0),
            ),
            (
                MilestoneBadgeSpec::new(MilestoneBadgeTier::Confidant).with_scale(-1.0),
                (48.0, 48.0),
            ),
            (
                MilestoneBadgeSpec::new(MilestoneBadgeTier::Forever).with_opacity(f32::NAN),
                (48.0, 48.0),
            ),
            (
                MilestoneBadgeSpec::new(MilestoneBadgeTier::Seed).with_scale(f32::INFINITY),
                (48.0, 48.0),
            ),
            (
                MilestoneBadgeSpec::new(MilestoneBadgeTier::Sprout),
                (f32::NEG_INFINITY, 48.0),
            ),
            (
                MilestoneBadgeSpec::new(MilestoneBadgeTier::Companion),
                (48.0, f32::NAN),
            ),
        ];
        for (spec, anchor) in cases {
            let mut cv = Canvas::new(96, 96, 2.0).unwrap();
            assert!(!draw_milestone_badge(&mut cv, spec, anchor));
            assert!(cv.into_frame().diagnostics().empty);
        }
    }

    #[test]
    fn milestone_badge_all_five_tiers_are_distinct_and_safe_at_2x_dpi() {
        let mut frames = Vec::new();
        for tier in MilestoneBadgeTier::ALL {
            let mut cv = Canvas::new(96, 96, 2.0).unwrap();
            assert!(draw_milestone_badge(
                &mut cv,
                MilestoneBadgeSpec::new(tier),
                (48.0, 48.0)
            ));
            let frame = cv.into_frame();
            assert_premul_and_unclipped(&frame, &format!("MilestoneBadge::{tier:?}"));
            frames.push((tier, frame));
        }

        // 五档两两像素必须有区分度
        for i in 0..frames.len() {
            for j in (i + 1)..frames.len() {
                assert_ne!(
                    frames[i].1.rgba, frames[j].1.rgba,
                    "{:?} 与 {:?} 像素不应完全相同",
                    frames[i].0, frames[j].0
                );
            }
        }

        // 同参数重复绘制必须确定性一致
        let mut cv_repeat = Canvas::new(96, 96, 2.0).unwrap();
        assert!(draw_milestone_badge(
            &mut cv_repeat,
            MilestoneBadgeSpec::new(MilestoneBadgeTier::Forever),
            (48.0, 48.0)
        ));
        assert_eq!(frames[4].1.rgba, cv_repeat.into_frame().rgba);
    }
}
