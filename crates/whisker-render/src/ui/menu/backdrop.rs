//! 弹出菜单高斯模糊背板：两趟可分离高斯模糊与降采样/双线性上采样。

use crate::frame::Frame;

use crate::ui::safe_scale;

/// 对弹出菜单背后的桌面截屏做两趟可分离高斯模糊，输出不透明 RGBA 帧供圆角裁剪合成。
pub fn blur_backdrop(src: &Frame, scale: f32) -> Frame {
    let (w, h) = (src.width as usize, src.height as usize);
    if w == 0 || h == 0 || src.rgba.len() != w.saturating_mul(h).saturating_mul(4) {
        return src.clone();
    }
    let s = safe_scale(scale);
    let down = w > 240 && h > 240;
    let (bw, bh, mut work) = if down {
        downsample_half(&src.rgba, w, h)
    } else {
        (w, h, src.rgba.clone())
    };
    let sigma = (if down { 5.0 * s } else { 9.0 * s }).clamp(3.0, 18.0);
    let kernel = gaussian_kernel(sigma);
    let mut tmp = vec![0u8; work.len()];
    blur_pass(&work, &mut tmp, bw, bh, &kernel, true);
    blur_pass(&tmp, &mut work, bw, bh, &kernel, false);
    let rgba = if down {
        upsample_bilinear(&work, bw, bh, w, h)
    } else {
        work
    };
    Frame {
        width: src.width,
        height: src.height,
        rgba,
    }
}

fn gaussian_kernel(sigma: f32) -> Vec<f32> {
    let r = (sigma * 2.5).ceil().clamp(2.0, 32.0) as usize;
    let two_s2 = 2.0 * sigma * sigma;
    let mut k = Vec::with_capacity(r * 2 + 1);
    let mut sum = 0.0f32;
    for i in -(r as isize)..=(r as isize) {
        let x = i as f32;
        let v = (-x * x / two_s2).exp();
        k.push(v);
        sum += v;
    }
    for v in &mut k {
        *v /= sum;
    }
    k
}

fn blur_pass(src: &[u8], dst: &mut [u8], w: usize, h: usize, kernel: &[f32], horiz: bool) {
    let r = (kernel.len() / 2) as isize;
    let (wi, hi) = (w as isize, h as isize);
    for y in 0..h {
        for x in 0..w {
            let (mut cr, mut cg, mut cb) = (0.0f32, 0.0f32, 0.0f32);
            for (ki, &wt) in kernel.iter().enumerate() {
                let d = ki as isize - r;
                let (sx, sy) = if horiz {
                    ((x as isize + d).clamp(0, wi - 1) as usize, y)
                } else {
                    (x, (y as isize + d).clamp(0, hi - 1) as usize)
                };
                let p = (sy * w + sx) * 4;
                cr += f32::from(src[p]) * wt;
                cg += f32::from(src[p + 1]) * wt;
                cb += f32::from(src[p + 2]) * wt;
            }
            let o = (y * w + x) * 4;
            dst[o] = cr.round().clamp(0.0, 255.0) as u8;
            dst[o + 1] = cg.round().clamp(0.0, 255.0) as u8;
            dst[o + 2] = cb.round().clamp(0.0, 255.0) as u8;
            dst[o + 3] = 255;
        }
    }
}

fn downsample_half(src: &[u8], w: usize, h: usize) -> (usize, usize, Vec<u8>) {
    let (dw, dh) = ((w / 2).max(1), (h / 2).max(1));
    let mut out = vec![0u8; dw * dh * 4];
    for y in 0..dh {
        let (y0, y1) = ((y * 2).min(h - 1), (y * 2 + 1).min(h - 1));
        for x in 0..dw {
            let (x0, x1) = ((x * 2).min(w - 1), (x * 2 + 1).min(w - 1));
            let idx = [
                (y0 * w + x0) * 4,
                (y0 * w + x1) * 4,
                (y1 * w + x0) * 4,
                (y1 * w + x1) * 4,
            ];
            let o = (y * dw + x) * 4;
            for c in 0..3 {
                let sum: u32 = idx.iter().map(|&i| u32::from(src[i + c])).sum();
                out[o + c] = ((sum + 2) / 4) as u8;
            }
            out[o + 3] = 255;
        }
    }
    (dw, dh, out)
}

fn upsample_bilinear(src: &[u8], sw: usize, sh: usize, dw: usize, dh: usize) -> Vec<u8> {
    let mut out = vec![0u8; dw * dh * 4];
    let sx_scale = if dw > 1 {
        (sw - 1) as f32 / (dw - 1) as f32
    } else {
        0.0
    };
    let sy_scale = if dh > 1 {
        (sh - 1) as f32 / (dh - 1) as f32
    } else {
        0.0
    };
    for y in 0..dh {
        let fy = y as f32 * sy_scale;
        let y0 = (fy.floor() as usize).min(sh - 1);
        let y1 = (y0 + 1).min(sh - 1);
        let wy = fy - y0 as f32;
        for x in 0..dw {
            let fx = x as f32 * sx_scale;
            let x0 = (fx.floor() as usize).min(sw - 1);
            let x1 = (x0 + 1).min(sw - 1);
            let wx = fx - x0 as f32;
            let (i00, i10, i01, i11) = (
                (y0 * sw + x0) * 4,
                (y0 * sw + x1) * 4,
                (y1 * sw + x0) * 4,
                (y1 * sw + x1) * 4,
            );
            let o = (y * dw + x) * 4;
            for c in 0..3 {
                let top = f32::from(src[i00 + c]) * (1.0 - wx) + f32::from(src[i10 + c]) * wx;
                let bot = f32::from(src[i01 + c]) * (1.0 - wx) + f32::from(src[i11 + c]) * wx;
                out[o + c] = (top * (1.0 - wy) + bot * wy).round().clamp(0.0, 255.0) as u8;
            }
            out[o + 3] = 255;
        }
    }
    out
}
