//! 渲染快照逐像素差异统计、阈值判定与高亮差异掩码图生成。

use super::png::RgbaImage;

/// 像素回归判定容差。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct DiffConfig {
    /// 单通道允许的最大绝对偏差（0..=255）；超过则记为变化像素。
    pub max_channel_diff: u8,
    /// 允许的变化像素占比上限（0.0..=1.0）。
    pub max_changed_ratio: f64,
}

impl Default for DiffConfig {
    fn default() -> Self {
        Self {
            max_channel_diff: 2,
            max_changed_ratio: 0.001,
        }
    }
}

/// 单张快照的回归对比结果。
#[derive(Debug, Clone, PartialEq)]
pub(super) struct DiffReport {
    pub baseline_size: (u32, u32),
    pub actual_size: (u32, u32),
    pub total_pixels: u64,
    pub changed_pixels: u64,
    pub changed_ratio: f64,
    pub max_channel_delta: u8,
    pub size_mismatch: bool,
    pub passed: bool,
}

/// 对比基线与当前渲染图像；未通过时同时生成高亮差异掩码图（洋红标注变化像素，红色标注尺寸越界区）。
pub(super) fn compare_rgba(
    baseline: &RgbaImage,
    actual: &RgbaImage,
    cfg: DiffConfig,
) -> (DiffReport, Option<RgbaImage>) {
    let bw = baseline.width;
    let bh = baseline.height;
    let aw = actual.width;
    let ah = actual.height;
    let size_mismatch = bw != aw || bh != ah;
    let out_w = bw.max(aw);
    let out_h = bh.max(ah);
    let total_pixels = u64::from(out_w) * u64::from(out_h);

    let mut changed_pixels = 0u64;
    let mut max_channel_delta = 0u8;
    let mut mask = RgbaImage::empty(out_w, out_h);

    for y in 0..out_h {
        for x in 0..out_w {
            let dst = ((y as usize) * (out_w as usize) + (x as usize)) * 4;
            let in_b = x < bw && y < bh;
            let in_a = x < aw && y < ah;
            if in_b && in_a {
                let bi = ((y as usize) * (bw as usize) + (x as usize)) * 4;
                let ai = ((y as usize) * (aw as usize) + (x as usize)) * 4;
                let bp = &baseline.rgba[bi..bi + 4];
                let ap = &actual.rgba[ai..ai + 4];
                let delta = bp[0]
                    .abs_diff(ap[0])
                    .max(bp[1].abs_diff(ap[1]))
                    .max(bp[2].abs_diff(ap[2]))
                    .max(bp[3].abs_diff(ap[3]));
                if delta > max_channel_delta {
                    max_channel_delta = delta;
                }
                if delta > cfg.max_channel_diff {
                    changed_pixels += 1;
                    // 洋红高亮变化像素，方便一眼定位骨骼/描边/裁剪偏移。
                    mask.rgba[dst..dst + 4].copy_from_slice(&[255, 0, 180, 255]);
                } else {
                    // 未超阈值区域保留暗化底图作为视觉上下文参考。
                    mask.rgba[dst] = ap[0] / 2;
                    mask.rgba[dst + 1] = ap[1] / 2;
                    mask.rgba[dst + 2] = ap[2] / 2;
                    mask.rgba[dst + 3] = ap[3] / 3;
                }
            } else {
                changed_pixels += 1;
                max_channel_delta = 255;
                mask.rgba[dst..dst + 4].copy_from_slice(&[255, 48, 48, 255]);
            }
        }
    }

    let changed_ratio = if total_pixels == 0 {
        0.0
    } else {
        changed_pixels as f64 / total_pixels as f64
    };
    let passed = !size_mismatch && changed_ratio <= cfg.max_changed_ratio;
    let report = DiffReport {
        baseline_size: (bw, bh),
        actual_size: (aw, ah),
        total_pixels,
        changed_pixels,
        changed_ratio,
        max_channel_delta,
        size_mismatch,
        passed,
    };
    let out_mask = if passed { None } else { Some(mask) };
    (report, out_mask)
}
