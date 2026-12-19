//! 敲键盘舞台道具：倾斜透视木质小桌沿与 4 排错位键帽机械键盘渲染。

mod layout;

use tiny_skia::{PathBuilder, Transform};
use whisker_core::{rig::RigPose, stage_prop::PropPhase};

use crate::{
    canvas::{self, Canvas},
    cat::{Look, rgb, rgba},
};

use self::layout::{KEY_ROWS, Quad, key_color, paw_hit};
use super::pop_transform;

/// 敲键盘道具：倾斜透视木质小桌沿 + 4 排错位键帽机械键盘（含空格、强调键与双爪拍击高亮）。
pub(super) fn draw_desk_keyboard(
    cv: &mut Canvas,
    rig: &RigPose,
    look: &Look,
    phase: PropPhase,
    body_t: Transform,
) -> Option<()> {
    let t = pop_transform(body_t, (136.0, 152.0), phase, 14.0);
    let active = matches!(phase, PropPhase::Active(_));

    // 柔和落地接触影
    if let Some(shadow) = canvas::oval(88.0, 150.0, 186.0, 161.0) {
        cv.fill(&shadow, rgba(0x2A_20_1A, 46), t);
    }

    // 倾斜透视桌面（左略近右略高，整体稳稳落在 192×192 画布内）
    let desk = Quad {
        tl: [86.0, 122.0],
        tr: [176.0, 118.0],
        bl: [94.0, 152.0],
        br: [186.0, 147.0],
    };
    let bevel_h = 6.2;
    let front_edge = Quad {
        tl: desk.bl,
        tr: desk.br,
        bl: [desk.bl[0] + 0.8, desk.bl[1] + bevel_h],
        br: [desk.br[0] - 0.5, desk.br[1] + bevel_h],
    };
    let left_edge = Quad {
        tl: desk.tl,
        tr: desk.bl,
        bl: [desk.tl[0] + 0.8, desk.tl[1] + bevel_h * 0.78],
        br: front_edge.bl,
    };

    if let Some(p) = left_edge.path() {
        cv.outlined(&p, rgb(0xB9_8A_58), look.outline, 1.9, t);
    }
    if let Some(p) = front_edge.path() {
        cv.outlined(&p, rgb(0xC9_9B_68), look.outline, 1.9, t);
    }
    let top_path = desk.path()?;
    cv.outlined(&top_path, rgb(0xE8_C5_98), look.outline, 2.2, t);

    // 桌沿高光条与细木纹
    let mut grain = PathBuilder::new();
    for (u0, v0, u1, v1) in [(0.04, 0.90, 0.96, 0.90), (0.08, 0.08, 0.34, 0.08)] {
        let a = desk.pt(u0, v0);
        let b = desk.pt(u1, v1);
        grain.move_to(a[0], a[1]);
        grain.line_to(b[0], b[1]);
    }
    if let Some(g) = grain.finish() {
        cv.stroke(&g, rgba(0xFF_F1_DA, 150), 1.3, t);
    }

    // 键盘底壳（带前侧厚度与凹陷定位板）
    let kb = desk.sub(0.06, 0.11, 0.94, 0.85);
    let kb_h = 3.2;
    let kb_front = Quad {
        tl: kb.bl,
        tr: kb.br,
        bl: [kb.bl[0], kb.bl[1] + kb_h],
        br: [kb.br[0], kb.br[1] + kb_h],
    };
    if let Some(p) = kb_front.path() {
        cv.outlined(&p, rgb(0x33_41_55), look.outline, 1.6, t);
    }
    if let Some(p) = kb.path() {
        cv.outlined(&p, rgb(0x47_55_69), look.outline, 1.8, t);
    }
    let plate = kb.sub(0.035, 0.08, 0.965, 0.90);
    if let Some(p) = plate.path() {
        cv.fill(&p, rgb(0x1E_29_3B), t);
    }

    // 根据近/远前爪高度计算实时按压强度（0=抬起，1=拍下）
    let near_paw = rig.legs[0].paw;
    let far_paw = rig.legs[1].paw;
    let near_press = if active {
        ((near_paw[1] - 133.2) / 4.2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let far_press = if active {
        ((far_paw[1] - 129.8) / 4.2).clamp(0.0, 1.0)
    } else {
        0.0
    };

    let rows = KEY_ROWS.len() as f32;
    let v_gap = 0.055;
    let row_h = (1.0 - v_gap * (rows + 1.0)) / rows;
    for (ri, row) in KEY_ROWS.iter().enumerate() {
        let v0 = v_gap + ri as f32 * (row_h + v_gap);
        let v1 = v0 + row_h;
        let total: f32 = row.iter().map(|(w, _)| *w).sum();
        let mut cursor = 0.0;
        let u_gap = 0.011;
        for &(w, tone) in *row {
            let u0 = cursor / total + u_gap * 0.5;
            let u1 = (cursor + w) / total - u_gap * 0.5;
            cursor += w;
            let key_q = plate.sub(u0, v0, u1, v1);
            let kc = key_q.center();
            let hit_near = paw_hit(kc, near_paw, near_press);
            let hit_far = paw_hit(kc, far_paw, far_press);
            let hit = hit_near.max(hit_far);
            let drawn = if hit > 0.05 {
                key_q.shifted_y(1.15 * hit)
            } else {
                key_q
            };
            let fill = key_color(tone, hit_near, hit_far);
            if let Some(p) = drawn.path() {
                cv.fill(&p, fill, t);
            }
            // 键帽顶沿细高光，突出 4 排立体层次
            let mut hi = PathBuilder::new();
            let a = drawn.pt(0.12, 0.16);
            let b = drawn.pt(0.88, 0.16);
            hi.move_to(a[0], a[1]);
            hi.line_to(b[0], b[1]);
            if let Some(hp) = hi.finish() {
                cv.stroke(
                    &hp,
                    rgba(0xFF_FF_FF, if hit > 0.3 { 200 } else { 115 }),
                    0.7,
                    t,
                );
            }
        }
    }
    Some(())
}
