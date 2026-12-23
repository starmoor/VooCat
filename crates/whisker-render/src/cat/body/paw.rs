//! 默认猫爪尖细节绘制：奶油色白袜、趾缝线条与粉色掌心肉垫/小肉球。

use super::super::*;
use super::{active_limb_thickness, norm2};

/// 爪尖细节：奶油色白袜 + 趾缝；若脚掌朝向镜头（高举天线腿或摊在地的另一只后爪），
/// 画出饱满粉色掌心肉垫与四颗圆润小肉球。
pub(in crate::cat) fn draw_articulated_paw(
    cv: &mut Canvas,
    leg: &LegRig,
    look: &Look,
    t: Transform,
) {
    let p = leg.paw;
    let (ux, uy) = norm2(p[0] - leg.knee[0], p[1] - leg.knee[1]);
    let (nx, ny) = (-uy, ux);
    let limb = active_limb_thickness();
    let limb_scaled = (limb - 1.0).abs() > 1e-5;
    let eff_width = if limb_scaled {
        (leg.width * limb).clamp(4.0, 36.0)
    } else {
        leg.width
    };

    if leg.pad_vis > 0.15 {
        // 脚掌朝向镜头：奶油色毛绒白爪严丝合缝收在描边内，再画粉色大肉垫 + 4 颗圆肉球
        let raised = (leg.hip[1] - p[1]) > 40.0;
        let r = if raised {
            let base_r = 7.8 + 0.5 * leg.paw_spread;
            if limb_scaled {
                (base_r * limb).clamp(5.0, 12.0)
            } else {
                base_r
            }
        } else {
            eff_width * 0.36
        };
        let cx = p[0] + ux * (if raised { 0.6 } else { -0.8 });
        let cy = p[1] + uy * (if raised { 0.6 } else { -0.8 });
        if let Some(mitten) = canvas::oval(cx - r, cy - r * 0.96, cx + r, cy + r * 0.92) {
            cv.fill(&mitten, look.cream, t);
        }

        let alpha = (leg.pad_vis * 250.0).clamp(0.0, 255.0) as u8;
        let pad_color = with_alpha(look.pink, alpha);
        let pad_hi = Color::from_rgba8(255, 226, 224, (alpha as f32 * 0.6) as u8);
        let base_scale = if raised { 0.92 } else { 0.68 };
        let scale = if limb_scaled {
            base_scale * (0.5 + 0.5 * limb)
        } else {
            base_scale
        };

        // 掌心大肉垫
        let mx = cx - ux * (1.2 * scale);
        let my = cy - uy * (1.2 * scale);
        if let Some(main_pad) = canvas::oval(
            mx - 3.8 * scale,
            my - 3.0 * scale,
            mx + 3.8 * scale,
            my + 3.2 * scale,
        ) {
            cv.fill(&main_pad, pad_color, t);
        }
        if let Some(hi) = PathBuilder::from_circle(mx - 1.0 * scale, my - 0.8 * scale, 1.0 * scale)
        {
            cv.fill(&hi, pad_hi, t);
        }

        // 四颗扇形排列的粉色小肉球（沿爪尖方向展开）
        let beans = [
            (-4.6, 1.8, 1.45),
            (-1.6, 4.0, 1.65),
            (1.6, 4.0, 1.65),
            (4.6, 1.8, 1.45),
        ];
        for (lat, fwd, br) in beans {
            let bx = cx + nx * (lat * scale) + ux * (fwd * scale);
            let by = cy + ny * (lat * scale) + uy * (fwd * scale);
            if let Some(bean) = PathBuilder::from_circle(bx, by, br * scale) {
                cv.fill(&bean, pad_color, t);
            }
        }
        return;
    }

    let spread = leg.paw_spread;
    let r = eff_width * (0.38 + 0.14 * spread);
    if let Some(mitten) = canvas::oval(p[0] - r, p[1] - r * 0.9, p[0] + r, p[1] + r * 0.72) {
        cv.fill(&mitten, look.cream, t);
    }
    let mut toes = PathBuilder::new();
    let base_dx = 2.6 + 2.1 * spread;
    let dx = if limb_scaled { base_dx * limb } else { base_dx };
    let splay = if spread > 0.72 { 1.6 } else { 0.0 };
    let sides: &[f32] = if spread > 0.72 {
        &[-1.0, 0.0, 1.0]
    } else {
        &[-1.0, 1.0]
    };
    for &side in sides {
        let bx = p[0] + nx * side * dx;
        let by = p[1] + ny * side * dx;
        toes.move_to(bx - ux * 3.0, by - uy * 3.0);
        toes.line_to(
            bx + ux * 2.4 + nx * side * splay,
            by + uy * 2.4 + ny * side * splay,
        );
    }
    if let Some(toes) = toes.finish() {
        let toe_w = if limb_scaled {
            (1.35 * (0.5 + 0.5 * limb)).clamp(1.1, 1.6)
        } else {
            1.35
        };
        cv.stroke(&toes, look.outline, toe_w, t);
    }
}
