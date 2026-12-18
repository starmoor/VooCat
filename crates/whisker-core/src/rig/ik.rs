//! 2D 骨骼的 2-Bone 解析逆运动学（IK）、四肢与尾巴构建及几何插值辅助函数。
//!
//! 子模块导航：四肢骨骼构建 `legs`、尾巴贝塞尔构建 `tail`。

mod legs;
mod tail;

use super::*;

pub(super) use legs::build_legs;
pub(super) use tail::build_tail;

/// 2-Bone 解析逆运动学（IK）：给定髋/肩关节 `hip`、目标落脚点 `paw`、
/// 上下段骨长 `l1`/`l2` 以及弯曲方向 `bend_sign`（前肘向后 `-1.0`，后膝向前 `+1.0`），
/// 精确求解自然弯曲的膝/肘关节位置。
pub(super) fn solve_2bone_ik(
    hip: [f32; 2],
    paw: [f32; 2],
    l1: f32,
    l2: f32,
    bend_sign: f32,
) -> [f32; 2] {
    if !l1.is_finite() || !l2.is_finite() || l1 <= 0.0 || l2 <= 0.0 {
        return hip;
    }
    let dx = paw[0] - hip[0];
    let dy = paw[1] - hip[1];
    let dist = dx.hypot(dy);
    if !dist.is_finite() {
        return hip;
    }
    let dist = dist.max(1e-3);
    let max_reach = (l1 + l2) * 0.995;
    let min_reach = (l1 - l2).abs().max(2.0).min(max_reach);
    let clamped = dist.clamp(min_reach, max_reach);

    let cos_a = ((l1 * l1 + clamped * clamped - l2 * l2) / (2.0 * l1 * clamped)).clamp(-1.0, 1.0);
    let sin_a = (1.0 - cos_a * cos_a).max(0.0).sqrt();

    let ux = dx / dist;
    let uy = dy / dist;
    // 垂直于 hip->paw 的法向量（y 轴向下，(-uy, ux) 指向屏幕右侧/前方）
    let px = -uy * bend_sign;
    let py = ux * bend_sign;

    [
        hip[0] + (ux * cos_a + px * sin_a) * l1,
        hip[1] + (uy * cos_a + py * sin_a) * l1,
    ]
}

pub(super) fn lerp2(a: [f32; 2], b: [f32; 2], t: f32) -> [f32; 2] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}

pub(super) fn rotate_pt(pt: [f32; 2], pivot: (f32, f32), degrees: f32) -> [f32; 2] {
    let rad = degrees.to_radians();
    let (s, c) = rad.sin_cos();
    let dx = pt[0] - pivot.0;
    let dy = pt[1] - pivot.1;
    [pivot.0 + dx * c - dy * s, pivot.1 + dx * s + dy * c]
}
