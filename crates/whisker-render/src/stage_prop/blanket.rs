//! 踩奶软垫毛毯道具渲染：柔软折叠格纹毛毯、滚边缝线与随双爪按压实时下陷的凹痕。

use tiny_skia::{PathBuilder, Transform};
use whisker_core::{rig::RigPose, stage_prop::PropPhase};

use crate::{
    canvas::{self, Canvas},
    cat::{Look, rgb, rgba},
};

use super::pop_transform;

/// 绘制踩奶用柔软折叠毛毯（位于猫躯干之后、双前爪之下）。
pub(super) fn draw_blanket(
    cv: &mut Canvas,
    rig: &RigPose,
    look: &Look,
    phase: PropPhase,
    body_t: Transform,
) -> Option<()> {
    let t = pop_transform(body_t, (132.0, 151.0), phase, 10.0);
    let active = matches!(phase, PropPhase::Active(_));

    let near_paw = rig.legs[0].paw;
    let far_paw = rig.legs[1].paw;
    let near_press = if active {
        ((near_paw[1] - 142.2) / 3.6).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let far_press = if active {
        ((far_paw[1] - 140.8) / 3.6).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let total_press = (near_press + far_press).min(1.2);

    // 落地柔和投影
    if let Some(shadow) = canvas::oval(92.0, 148.0, 174.0, 160.0) {
        cv.fill(&shadow, rgba(0x2A_20_1A, 42), t);
    }

    // 底层折叠厚度（微随总按压量略微横向鼓出、纵向压扁）
    let bulge = total_press * 1.4;
    let sink = total_press * 1.1;
    let base = canvas::rounded_rect(95.0 - bulge, 136.0 + sink, 171.0 + bulge, 156.0, 11.0)?;
    cv.outlined(&base, rgb(0xD5_C2_E0), look.outline, 2.2, t);

    // 上层蓬松毯面
    let top = canvas::rounded_rect(
        97.0 - bulge * 0.7,
        131.0 + sink,
        169.0 + bulge * 0.7,
        150.0,
        10.0,
    )?;
    cv.outlined(&top, rgb(0xEC_E0_F3), look.outline, 2.0, t);

    // 柔和高光折边与交叉衍缝格纹（裁剪在毯面内，避免出边）
    let quilt_t = t;
    cv.clipped(&top, quilt_t, |layer| {
        if let Some(hi) = canvas::oval(104.0, 129.0 + sink, 162.0, 141.0 + sink) {
            layer.fill(&hi, rgba(0xFF_FA_FF, 135), Transform::identity());
        }
        let mut lines = PathBuilder::new();
        for x in [109.0, 124.0, 139.0, 154.0] {
            lines.move_to(x - 6.0, 130.0);
            lines.line_to(x + 6.0, 152.0);
        }
        for y in [136.5, 143.5] {
            lines.move_to(96.0, y + sink * 0.5);
            lines.line_to(170.0, y + sink * 0.5);
        }
        if let Some(lp) = lines.finish() {
            layer.stroke(&lp, rgba(0xB9_9E_C9, 120), 1.3, Transform::identity());
        }
        // 双爪按压凹痕（按压越深，阴影越明显且伴随浅色褶皱边缘）
        for (paw, press) in [(far_paw, far_press), (near_paw, near_press)] {
            if press <= 0.08 {
                continue;
            }
            let cx = paw[0].clamp(106.0, 160.0);
            let cy = (paw[1] + 2.2).clamp(137.0, 148.0);
            let rx = 7.5 + 3.2 * press;
            let ry = 3.2 + 1.8 * press;
            if let Some(dimple) = canvas::oval(cx - rx, cy - ry, cx + rx, cy + ry) {
                let alpha = (press * 115.0).clamp(0.0, 130.0) as u8;
                layer.fill(&dimple, rgba(0x9E_81_B0, alpha), Transform::identity());
            }
            let mut fold = PathBuilder::new();
            fold.move_to(cx - rx * 0.85, cy + ry * 0.55);
            fold.quad_to(cx, cy + ry * 1.25, cx + rx * 0.85, cy + ry * 0.55);
            if let Some(fp) = fold.finish() {
                let alpha = (press * 145.0).clamp(0.0, 160.0) as u8;
                layer.stroke(&fp, rgba(0xFF_FF_FF, alpha), 1.1, Transform::identity());
            }
        }
    });

    // 右侧小流苏/毛边点缀
    let mut fringe = PathBuilder::new();
    for dy in [-3.5, 0.5, 4.5] {
        fringe.move_to(169.0 + bulge * 0.5, 147.0 + dy);
        fringe.line_to(174.5 + bulge * 0.5, 148.5 + dy);
    }
    if let Some(fp) = fringe.finish() {
        cv.stroke(&fp, look.outline, 1.4, t);
    }
    Some(())
}
