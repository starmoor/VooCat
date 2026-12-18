//! 连续眉眼通道渲染：毛色上眼睑压眉/倾斜遮盖、好奇挑眉弧线与毛色下眼睑上推。

use super::super::super::*;

/// 连续眉眼通道渲染：毛色上眼睑压眉/倾斜遮盖 + 好奇挑眉弧线 + 毛色下眼睑上推。
/// 仅在 `(brow_press, brow_tilt, lower_lid)` 任一非零时调用，保持默认路径 100% 零回归。
pub(super) fn draw_eye_expression_lids(
    cv: &mut Canvas,
    (ex, ey): (f32, f32),
    (rx, ry): (f32, f32),
    dir: f32,
    rig: &RigPose,
    look: &Look,
    eye_t: Transform,
) {
    let press = rig.brow_press.max(0.0);
    let raise = (-rig.brow_press).max(0.0);
    let tilt = rig.brow_tilt;
    let low = rig.lower_lid.max(0.0);
    let has_upper_cover = press > 1e-3 || tilt.abs() > 1e-3;
    let eye_mask = canvas::oval(ex - rx - 1.4, ey - ry - 1.4, ex + rx + 1.4, ey + ry + 1.4);

    // 1. 上眼睑压迫与八字/倒八字倾斜（dir = -1 左眼，dir = +1 右眼；内眼角在 ex - dir * rx）
    let mut upper_lowest_y = ey - ry;
    if has_upper_cover {
        let tilt_dy = tilt * ry * 0.42;
        let base_drop = press * ry * 0.74;
        let inner_y = (ey - ry + base_drop + tilt_dy).clamp(ey - ry * 1.05, ey + ry * 0.45);
        let outer_y = (ey - ry + base_drop - tilt_dy).clamp(ey - ry * 1.05, ey + ry * 0.45);
        let mid_y = (inner_y + outer_y) * 0.5 - 1.2 * (1.0 - press * 0.6);
        upper_lowest_y = inner_y.max(outer_y).max(mid_y);

        let inner_x = ex - dir * (rx + 1.6);
        let outer_x = ex + dir * (rx + 1.6);
        let mut cover = PathBuilder::new();
        cover.move_to(inner_x, ey - ry - 2.8);
        cover.line_to(outer_x, ey - ry - 2.8);
        cover.line_to(outer_x, outer_y);
        cover.quad_to(ex, mid_y, inner_x, inner_y);
        cover.close();
        if let (Some(mask), Some(cover)) = (&eye_mask, cover.finish()) {
            cv.clipped(mask, eye_t, |layer| {
                layer.fill(&cover, look.fur, Transform::identity());
            });
        }

        let mut crease = PathBuilder::new();
        crease.move_to(ex - dir * (rx + 0.4), inner_y);
        crease.quad_to(ex, mid_y, ex + dir * (rx + 0.4), outer_y);
        if tilt <= 0.25 {
            crease.move_to(ex + dir * (rx - 0.2), outer_y);
            crease.line_to(ex + dir * (rx + 1.0), outer_y - 1.8);
        }
        if let Some(crease) = crease.finish() {
            cv.stroke(&crease, look.outline, 2.3, eye_t);
        }
    } else {
        // 无上睑压迫时保留标准上睫毛弧线
        let mut lash = PathBuilder::new();
        lash.move_to(ex - 9.8, ey - ry * 0.2);
        lash.quad_to(ex, ey - ry * 1.12, ex + 9.8, ey - ry * 0.2);
        lash.move_to(ex + dir * 9.6, ey - ry * 0.22);
        lash.line_to(ex + dir * 10.8, ey - ry * 0.42);
        if let Some(lash) = lash.finish() {
            cv.stroke(&lash, look.outline, 2.3, eye_t);
        }
    }

    // 2. 好奇挑眉弧线（brow_press < 0 时在眼眶上方浮出轻盈眉弧）
    if raise > 1e-3 {
        let lift = raise * 4.2;
        let brow_y = ey - ry - 2.2 - lift;
        let tilt_shift = tilt * 2.0;
        let mut brow = PathBuilder::new();
        brow.move_to(ex - dir * 6.4, brow_y + 0.8 + tilt_shift);
        brow.quad_to(
            ex + dir * 0.5,
            brow_y - 2.6 - lift * 0.35,
            ex + dir * 7.6,
            brow_y + 1.2 - tilt_shift,
        );
        if let Some(brow) = brow.finish() {
            cv.stroke(&brow, look.outline, 1.9, eye_t);
        }
    }

    // 3. 下眼睑上推（开心眯眼笑或半睁不耐烦），与上眼睑保留至少 2.5px 缝隙避免完全吞没瞳孔
    if low > 1e-3 {
        let min_edge_y = (upper_lowest_y + 2.5).min(ey + ry * 0.85);
        let edge_y = (ey + ry - low * ry * 0.62).max(min_edge_y);
        let arch_y = (edge_y - (1.8 + 2.0 * low)).max(upper_lowest_y + 1.2);
        let mut cover = PathBuilder::new();
        cover.move_to(ex - rx - 1.6, edge_y);
        cover.quad_to(ex, arch_y, ex + rx + 1.6, edge_y);
        cover.line_to(ex + rx + 1.6, ey + ry + 2.4);
        cover.line_to(ex - rx - 1.6, ey + ry + 2.4);
        cover.close();
        if let (Some(mask), Some(cover)) = (&eye_mask, cover.finish()) {
            cv.clipped(mask, eye_t, |layer| {
                layer.fill(&cover, look.fur, Transform::identity());
            });
        }
        let mut lower_line = PathBuilder::new();
        lower_line.move_to(ex - rx * 0.92, edge_y);
        lower_line.quad_to(ex, arch_y, ex + rx * 0.92, edge_y);
        if let Some(lower_line) = lower_line.finish() {
            cv.stroke(&lower_line, look.outline, 1.7, eye_t);
        }
    }
}
