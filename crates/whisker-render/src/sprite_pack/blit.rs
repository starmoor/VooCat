//! 序列帧条带的最近邻缩放、水平镜像、脚底基线对齐与预乘 alpha 合成。

use crate::frame::Frame;

use super::SpriteStrip;

/// 判定为像素风/小尺寸精灵图的边长阈值；放大倍率 `>= 2` 时取整数倍避免像素格不均。
const PIXEL_ART_SNAP_MAX_DIM: u32 = 64;

/// 将指定条带与相位的单帧按目标上限最近邻缩放并锚定到底部基线，合成到 `dst`。
#[allow(clippy::too_many_arguments)]
pub(super) fn blit_strip(
    strip: &SpriteStrip,
    phase: f32,
    facing_left: bool,
    anchor_scale: f32,
    max_w_px: f32,
    max_h_px: f32,
    baseline_px: f32,
    dst: &mut Frame,
) -> bool {
    let Some(expected_dst_len) = (dst.width as usize)
        .checked_mul(dst.height as usize)
        .and_then(|n| n.checked_mul(4))
    else {
        return false;
    };
    if dst.width == 0 || dst.height == 0 || dst.rgba.len() < expected_dst_len {
        return false;
    }

    let frame = strip.frame_at(phase);
    let raw_scale = (max_w_px / frame.width as f32).min(max_h_px / frame.height as f32);
    let fit_scale = if raw_scale >= 2.0
        && frame.width <= PIXEL_ART_SNAP_MAX_DIM
        && frame.height <= PIXEL_ART_SNAP_MAX_DIM
    {
        raw_scale.floor()
    } else {
        raw_scale
    };
    let draw_w = ((frame.width as f32 * fit_scale).round() as u32).max(1);
    let draw_h = ((frame.height as f32 * fit_scale).round() as u32).max(1);

    let anchor_x_px = (frame.anchor_x as f32 * anchor_scale).round() as i64;
    let anchor_y_px = (frame.anchor_y as f32 * anchor_scale).round() as i64;
    let origin_x = (i64::from(dst.width) - i64::from(draw_w)) / 2 + anchor_x_px;
    let origin_y = baseline_px.round() as i64 - i64::from(draw_h) + anchor_y_px;
    let dst_w = i64::from(dst.width);
    let dst_h = i64::from(dst.height);

    let y_start = origin_y.max(0);
    let y_end = (origin_y + i64::from(draw_h)).min(dst_h);
    let x_start = origin_x.max(0);
    let x_end = (origin_x + i64::from(draw_w)).min(dst_w);
    if x_start >= x_end || y_start >= y_end {
        return true;
    }

    let dst_stride = dst.width as usize * 4;
    let src_stride = frame.width as usize * 4;
    for dy in y_start..y_end {
        let local_y = (dy - origin_y) as u64;
        let sy = ((local_y * u64::from(frame.height)) / u64::from(draw_h))
            .min(u64::from(frame.height - 1)) as usize;
        let src_row = sy * src_stride;
        let dst_row = dy as usize * dst_stride;
        for dx in x_start..x_end {
            let local_x = (dx - origin_x) as u64;
            let mut sx = ((local_x * u64::from(frame.width)) / u64::from(draw_w))
                .min(u64::from(frame.width - 1)) as usize;
            if facing_left {
                sx = frame.width as usize - 1 - sx;
            }
            let si = src_row + sx * 4;
            let sa = frame.rgba[si + 3];
            if sa == 0 {
                continue;
            }
            let di = dst_row + dx as usize * 4;
            if sa == 255 {
                dst.rgba[di..di + 4].copy_from_slice(&frame.rgba[si..si + 4]);
            } else {
                let inv = 255 - u32::from(sa);
                for c in 0..4 {
                    let blended = u32::from(frame.rgba[si + c])
                        + (u32::from(dst.rgba[di + c]) * inv + 127) / 255;
                    dst.rgba[di + c] = blended.min(255) as u8;
                }
            }
        }
    }
    true
}
