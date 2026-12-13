//! 默认猫四节点蓬松尾巴与炸毛瓶刷尾的曲线采样与绘制。

use super::super::*;
use super::norm2;

/// 在三次贝塞尔尾巴曲线上采样位置与单位法线。
pub(in crate::cat) fn sample_cubic_tail(t: &[[f32; 2]; 4], u: f32) -> ([f32; 2], (f32, f32)) {
    let m = 1.0 - u;
    let m2 = m * m;
    let u2 = u * u;
    let x = m2 * m * t[0][0] + 3.0 * m2 * u * t[1][0] + 3.0 * m * u2 * t[2][0] + u2 * u * t[3][0];
    let y = m2 * m * t[0][1] + 3.0 * m2 * u * t[1][1] + 3.0 * m * u2 * t[2][1] + u2 * u * t[3][1];
    let dx = 3.0 * m2 * (t[1][0] - t[0][0])
        + 6.0 * m * u * (t[2][0] - t[1][0])
        + 3.0 * u2 * (t[3][0] - t[2][0]);
    let dy = 3.0 * m2 * (t[1][1] - t[0][1])
        + 6.0 * m * u * (t[2][1] - t[1][1])
        + 3.0 * u2 * (t[3][1] - t[2][1]);
    let (tx, ty) = norm2(dx, dy);
    ([x, y], (-ty, tx))
}

/// 四节点蓬松尾巴：外轮廓描边 + 主毛色 + 尾梢深色虎斑；炸毛时变成蓬松炸刺的瓶刷尾。
pub(in crate::cat) fn draw_tail_rig(
    cv: &mut Canvas,
    rig: &RigPose,
    look: &Look,
    body_t: Transform,
) -> Option<()> {
    let t = rig.tail;
    let mut tb = PathBuilder::new();
    tb.move_to(t[0][0], t[0][1]);
    tb.cubic_to(t[1][0], t[1][1], t[2][0], t[2][1], t[3][0], t[3][1]);
    let tail = tb.finish()?;
    let width = 11.8 + rig.fur_puff * 5.2;

    // 炸毛瓶刷尾毛刺：沿真实贝塞尔曲线采样，先描外轮廓再与尾身无缝融合，绝不浮空穿帮
    let mut tail_spikes: Vec<Path> = Vec::new();
    let mut spike_alpha = 0u8;
    if rig.fur_puff > 0.50 {
        let u_puff = ((rig.fur_puff - 0.50) / 0.50).clamp(0.0, 1.0);
        let spike_amp = u_puff * u_puff * (3.0 - 2.0 * u_puff);
        let fade = (spike_amp * 3.0).clamp(0.0, 1.0);
        if fade > 0.01 {
            spike_alpha = (255.0 * fade) as u8;
            let edge_col = with_alpha(look.outline, spike_alpha);
            for (idx, u) in [0.28f32, 0.50, 0.72, 0.90].into_iter().enumerate() {
                let (pt, (nx, ny)) = sample_cubic_tail(&t, u);
                let (tx, ty) = (ny, -nx);
                let reach = width * 0.48 + (7.5 + (idx % 2) as f32 * 2.0) * spike_amp;
                for side in [-1.0f32, 1.0] {
                    let mut sb = PathBuilder::new();
                    sb.move_to(pt[0] - tx * 4.5, pt[1] - ty * 4.5);
                    sb.line_to(
                        pt[0] + nx * side * reach - tx * 2.0,
                        pt[1] + ny * side * reach - ty * 2.0,
                    );
                    sb.line_to(pt[0] + tx * 4.5, pt[1] + ty * 4.5);
                    sb.close();
                    if let Some(sp) = sb.finish() {
                        cv.stroke(&sp, edge_col, LINE * 1.4, body_t);
                        tail_spikes.push(sp);
                    }
                }
            }
        }
    }

    cv.stroke(&tail, look.outline, width + 5.6, body_t);
    let spike_fur = with_alpha(look.fur, spike_alpha);
    for sp in &tail_spikes {
        cv.fill(sp, spike_fur, body_t);
    }
    cv.stroke(&tail, look.fur, width, body_t);

    let mut tip = PathBuilder::new();
    let (mx, my) = ((t[2][0] + t[3][0]) * 0.5, (t[2][1] + t[3][1]) * 0.5);
    tip.move_to(mx, my);
    tip.line_to(t[3][0], t[3][1]);
    if let Some(tip) = tip.finish() {
        cv.stroke(&tip, coat::tail_tip_color(look), width - 0.3, body_t);
    }
    Some(())
}
