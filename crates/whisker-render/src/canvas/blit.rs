//! 画布像素级覆写（覆盖率遮罩）与预乘位图贴图辅助方法。

use tiny_skia::{Color, FilterQuality, Pixmap, PixmapPaint, Transform};

use super::Canvas;

impl Canvas {
    /// 在像素坐标处盖一层覆盖率遮罩，按 `color` 上色。覆盖率按行优先排列，取值 0 到 1。
    /// 文字与非矢量贴图用得上。越界的部分自动裁掉。
    pub fn paint_coverage(
        &mut self,
        x: i32,
        y: i32,
        width: u32,
        height: u32,
        coverage: &[f32],
        color: Color,
    ) {
        let (cw, ch) = self.pixel_size();
        // tiny-skia 的颜色分量都是 0 到 1 的浮点，不是 u8。先预乘再换算到 0 到 255。
        let a = color.alpha();
        if !a.is_finite() || a <= 0.0 || width == 0 || height == 0 {
            return;
        }
        let (red, green, blue) = (
            color.red() * a * 255.0,
            color.green() * a * 255.0,
            color.blue() * a * 255.0,
        );
        let alpha255 = a * 255.0;
        let width_usize = width as usize;
        let (cw_i64, ch_i64) = (i64::from(cw), i64::from(ch));
        for row in 0..height {
            let py = i64::from(y) + i64::from(row);
            if py < 0 || py >= ch_i64 {
                continue;
            }
            let Some(row_off) = (row as usize).checked_mul(width_usize) else {
                return;
            };
            if row_off >= coverage.len() {
                return;
            }
            for col in 0..width {
                let px = i64::from(x) + i64::from(col);
                if px < 0 || px >= cw_i64 {
                    continue;
                }
                let Some(&raw_c) = row_off
                    .checked_add(col as usize)
                    .and_then(|k| coverage.get(k))
                else {
                    return;
                };
                if !raw_c.is_finite() || raw_c <= 0.0 {
                    continue;
                }
                let c = raw_c.min(1.0);
                let i = (py as usize * cw as usize + px as usize) * 4;
                let keep = 1.0 - a * c;
                let px8 = &mut self.pixmap.data_mut()[i..i + 4];
                for (channel, src) in px8.iter_mut().zip([red, green, blue]) {
                    *channel = (src * c + f32::from(*channel) * keep)
                        .round()
                        .clamp(0.0, 255.0) as u8;
                }
                px8[3] = (alpha255 * c + f32::from(px8[3]) * keep)
                    .round()
                    .clamp(0.0, 255.0) as u8;
            }
        }
    }

    /// 把一张预乘像素图贴到画布上，左上角在逻辑坐标 `(x, y)`。两者按像素一比一对应。
    pub fn paste(&mut self, pixmap: &Pixmap, x: f32, y: f32) {
        let px = (x * self.scale).round() as i32;
        let py = (y * self.scale).round() as i32;
        self.pixmap.draw_pixmap(
            px,
            py,
            pixmap.as_ref(),
            &PixmapPaint::default(),
            Transform::identity(),
            None,
        );
    }

    /// 把一张预乘像素图贴到画布上，左上角在像素坐标 `(px, py)`，再经过 `t`。
    /// `t` 作用在像素坐标上。文字是按像素栅格化的，要跟着道具转、压扁时只有这条路。
    pub fn paste_px_with(&mut self, pixmap: &Pixmap, px: i32, py: i32, t: Transform) {
        // 默认是就近取样，字一转或者一缩放边缘就是锯齿。
        let paint = PixmapPaint {
            quality: FilterQuality::Bilinear,
            ..PixmapPaint::default()
        };
        if t.is_finite() {
            self.pixmap
                .draw_pixmap(px, py, pixmap.as_ref(), &paint, t, None);
        }
    }
}
