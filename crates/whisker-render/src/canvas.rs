//! Canvas：tiny-skia 的薄封装。统一线型、路径构造与裁剪，画法代码只管形状与颜色。
//!
//! 变换的执行顺序是：画法给的局部变换、view、缩放到像素。tiny-skia 的 `post_*` 表示后执行，
//! 所以链式调用从左往右读就是执行顺序，和 Skia 同名方法含义相反，拼变换时别凭记忆写。

use tiny_skia::{
    Color, FillRule, FilterQuality, LineCap, LineJoin, Mask, Paint, Pixmap, PixmapPaint, Stroke,
    Transform,
};

use crate::frame::Frame;

pub struct Canvas {
    pixmap: Pixmap,
    /// 逻辑坐标到像素的缩放。线宽与坐标都按它放大。
    scale: f32,
    /// 当前坐标系相对外层的变换。裁剪图层靠它让内容跟着裁剪形状走。
    view: Transform,
    /// 裁剪用的暂存层，按需分配后复用，不每帧分配。
    scratch: Option<Pixmap>,
    /// 裁剪蒙版，同样按需分配后清空复用。
    mask: Option<Mask>,
}

impl Canvas {
    /// 建一张逻辑尺寸 `width × height` 的画布。缩放不是正的有限数时按 1 处理。
    pub fn new(width: u32, height: u32, scale: f32) -> Option<Canvas> {
        let scale = if scale.is_finite() && scale > 0.0 {
            scale
        } else {
            1.0
        };
        let pw = (width as f32 * scale).round().max(1.0) as u32;
        let ph = (height as f32 * scale).round().max(1.0) as u32;
        Some(Canvas {
            pixmap: Pixmap::new(pw, ph)?,
            scale,
            view: Transform::identity(),
            scratch: None,
            mask: None,
        })
    }

    /// 像素尺寸。
    pub fn pixel_size(&self) -> (u32, u32) {
        (self.pixmap.width(), self.pixmap.height())
    }

    fn paint(color: Color) -> Paint<'static> {
        let mut paint = Paint {
            anti_alias: true,
            ..Paint::default()
        };
        paint.set_color(color);
        paint
    }

    fn stroke_style(width: f32) -> Stroke {
        Stroke {
            width,
            line_join: LineJoin::Round,
            line_cap: LineCap::Round,
            ..Stroke::default()
        }
    }

    fn device(&self, t: Transform) -> Transform {
        t.post_concat(self.view)
            .post_concat(Transform::from_scale(self.scale, self.scale))
    }

    pub fn fill(&mut self, path: &tiny_skia::Path, color: Color, t: Transform) {
        let t = self.device(t);
        self.pixmap
            .fill_path(path, &Self::paint(color), FillRule::Winding, t, None);
    }

    pub fn stroke(&mut self, path: &tiny_skia::Path, color: Color, width: f32, t: Transform) {
        let t = self.device(t);
        self.pixmap.stroke_path(
            path,
            &Self::paint(color),
            &Self::stroke_style(width),
            t,
            None,
        );
    }

    /// 填充并描边。描边居中压在轮廓上，一半在外一半在内。
    pub fn outlined(
        &mut self,
        path: &tiny_skia::Path,
        fill_color: Color,
        outline_color: Color,
        width: f32,
        t: Transform,
    ) {
        self.fill(path, fill_color, t);
        self.stroke(path, outline_color, width, t);
    }

    /// 先用两倍线宽把一组形状的并集描一圈，再逐个填色。形状之间不会出现互相切割的内线，
    /// 腿和身体这种连成一体的部位用它。
    pub fn outlined_union(
        &mut self,
        paths: &[&tiny_skia::Path],
        fill_color: Color,
        outline_color: Color,
        width: f32,
        t: Transform,
    ) {
        for path in paths {
            self.stroke(path, outline_color, width * 2.0, t);
        }
        for path in paths {
            self.fill(path, fill_color, t);
        }
    }

    /// 只在 `clip` 内部画东西。`draw` 里的坐标和 `clip` 在同一个局部空间里，
    /// `clip_t` 同时作用于裁剪形状与内容，所以内容会跟着形状一起动。
    pub fn clipped(
        &mut self,
        clip: &tiny_skia::Path,
        clip_t: Transform,
        draw: impl for<'a> FnOnce(&'a mut Canvas),
    ) {
        let (w, h) = self.pixel_size();
        let scratch = self
            .scratch
            .take()
            .filter(|p| p.width() == w && p.height() == h)
            .or_else(|| Pixmap::new(w, h));
        let Some(scratch) = scratch else {
            return;
        };
        let mut layer = Canvas {
            pixmap: scratch,
            scale: self.scale,
            view: self.view.post_concat(clip_t),
            scratch: None,
            mask: None,
        };
        layer.pixmap.fill(Color::TRANSPARENT);
        draw(&mut layer);
        let clip_device = self.device(clip_t);
        // 暂存层无论走哪条出口都要还回去，下次裁剪才不用重新分配。
        let Some(mask) = sized_mask(&mut self.mask, w, h) else {
            self.scratch = Some(layer.pixmap);
            return;
        };
        // fill_path 是往蒙版上叠画，复用的蒙版要先清空。
        mask.clear();
        mask.fill_path(clip, FillRule::Winding, true, clip_device);
        let pixmap = layer.pixmap;
        self.pixmap.draw_pixmap(
            0,
            0,
            pixmap.as_ref(),
            &PixmapPaint::default(),
            Transform::identity(),
            Some(&*mask),
        );
        self.scratch = Some(pixmap);
    }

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

    /// 逻辑坐标到像素的缩放。文字要按它栅格化才清晰。
    pub fn scale(&self) -> f32 {
        self.scale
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

    /// 将给定像素矩形与画布的交集区域清零为全透明（用于窗后探头遮挡躯干）。
    pub fn clear_pixel_rect(&mut self, x: i32, y: i32, w: i32, h: i32) {
        if w <= 0 || h <= 0 {
            return;
        }
        let (cw, ch) = self.pixel_size();
        let x0 = i64::from(x).clamp(0, i64::from(cw)) as usize;
        let y0 = i64::from(y).clamp(0, i64::from(ch)) as usize;
        let x1 = (i64::from(x) + i64::from(w)).clamp(0, i64::from(cw)) as usize;
        let y1 = (i64::from(y) + i64::from(h)).clamp(0, i64::from(ch)) as usize;
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let stride = cw as usize * 4;
        let row_bytes = (x1 - x0) * 4;
        let data = self.pixmap.data_mut();
        for row in y0..y1 {
            let start = row * stride + x0 * 4;
            data[start..start + row_bytes].fill(0);
        }
    }

    /// 将给定像素矩形内非透明像素替换为淡暗剪影（预乘 RGBA，用于窗后阴影穿行）。
    pub fn shadow_pixel_rect(&mut self, x: i32, y: i32, w: i32, h: i32, alpha_scale: f32) {
        self.shadow_pixel_rects(&[(x, y, w, h)], alpha_scale);
    }

    /// 将多个像素矩形并集内的非透明像素一次替换为淡暗剪影，避免重叠窗口区域被重复压暗。
    pub fn shadow_pixel_rects(&mut self, rects: &[(i32, i32, i32, i32)], alpha_scale: f32) {
        if rects.is_empty() || !alpha_scale.is_finite() {
            return;
        }
        let scale = alpha_scale.clamp(0.0, 1.0);
        if scale <= 0.0 {
            for &(x, y, w, h) in rects {
                self.clear_pixel_rect(x, y, w, h);
            }
            return;
        }
        let (cw, ch) = self.pixel_size();
        let (cw_i64, ch_i64) = (i64::from(cw), i64::from(ch));
        let clipped: Vec<(usize, usize, usize, usize)> = rects
            .iter()
            .filter_map(|&(x, y, w, h)| {
                if w <= 0 || h <= 0 {
                    return None;
                }
                let x0 = i64::from(x).clamp(0, cw_i64) as usize;
                let y0 = i64::from(y).clamp(0, ch_i64) as usize;
                let x1 = (i64::from(x) + i64::from(w)).clamp(0, cw_i64) as usize;
                let y1 = (i64::from(y) + i64::from(h)).clamp(0, ch_i64) as usize;
                (x0 < x1 && y0 < y1).then_some((x0, y0, x1, y1))
            })
            .collect();
        if clipped.is_empty() {
            return;
        }
        let min_x = clipped.iter().map(|r| r.0).min().unwrap_or(0);
        let min_y = clipped.iter().map(|r| r.1).min().unwrap_or(0);
        let max_x = clipped.iter().map(|r| r.2).max().unwrap_or(0);
        let max_y = clipped.iter().map(|r| r.3).max().unwrap_or(0);
        let stride = cw as usize * 4;
        let data = self.pixmap.data_mut();
        for row in min_y..max_y {
            let row_start = row * stride;
            for col in min_x..max_x {
                if !clipped
                    .iter()
                    .any(|&(x0, y0, x1, y1)| col >= x0 && col < x1 && row >= y0 && row < y1)
                {
                    continue;
                }
                let i = row_start + col * 4;
                let a = data[i + 3];
                if a == 0 {
                    continue;
                }
                let na = (f32::from(a) * scale).round().clamp(1.0, 255.0);
                let factor = na / 255.0;
                data[i] = (20.0 * factor).round() as u8;
                data[i + 1] = (24.0 * factor).round() as u8;
                data[i + 2] = (30.0 * factor).round() as u8;
                data[i + 3] = na as u8;
            }
        }
    }

    pub fn into_frame(self) -> Frame {
        Frame::from_pixmap(self.pixmap)
    }
}

/// 尺寸对得上的蒙版，对不上或还没有就重新分配。分配失败返回 None。
fn sized_mask(slot: &mut Option<Mask>, width: u32, height: u32) -> Option<&mut Mask> {
    if slot
        .as_ref()
        .is_none_or(|m| m.width() != width || m.height() != height)
    {
        *slot = Some(Mask::new(width, height)?);
    }
    slot.as_mut()
}

/// 椭圆，用左右上下四条边界定。
pub fn oval(l: f32, t: f32, r: f32, b: f32) -> Option<tiny_skia::Path> {
    tiny_skia::PathBuilder::from_oval(tiny_skia::Rect::from_ltrb(l, t, r, b)?)
}

/// 圆角矩形。宽或高不是正数时返回 None。
pub fn rounded_rect(l: f32, t: f32, r: f32, b: f32, radius: f32) -> Option<tiny_skia::Path> {
    if !(l.is_finite() && t.is_finite() && r.is_finite() && b.is_finite() && r > l && b > t) {
        return None;
    }
    // clamp 的下界不能大于上界，否则会 panic，所以先各自取最值再合；非有限圆角按 0 处理。
    let safe_r = if radius.is_finite() { radius } else { 0.0 };
    let rad = safe_r.max(0.0).min((r - l) / 2.0).min((b - t) / 2.0);
    let mut pb = tiny_skia::PathBuilder::new();
    pb.move_to(l + rad, t);
    pb.line_to(r - rad, t);
    pb.quad_to(r, t, r, t + rad);
    pb.line_to(r, b - rad);
    pb.quad_to(r, b, r - rad, b);
    pb.line_to(l + rad, b);
    pb.quad_to(l, b, l, b - rad);
    pb.line_to(l, t + rad);
    pb.quad_to(l, t, l + rad, t);
    pb.close();
    pb.finish()
}

/// 尖角磨圆的三角形：底边两端 `a`、`b`，顶点 `tip`。
pub fn rounded_tri(
    a: (f32, f32),
    b: (f32, f32),
    tip: (f32, f32),
    round: f32,
) -> Option<tiny_skia::Path> {
    let safe_round = if round.is_finite() {
        round.max(0.0)
    } else {
        0.0
    };
    // 在离顶点还剩 round 的位置停下，用二次曲线绕过尖角。
    let shorten = |from: (f32, f32), to: (f32, f32)| -> (f32, f32) {
        let (dx, dy) = (to.0 - from.0, to.1 - from.1);
        let len = (dx * dx + dy * dy).sqrt();
        if !len.is_finite() || len <= f32::EPSILON {
            return to;
        }
        let cut = safe_round.min(len / 2.0);
        (to.0 - dx / len * cut, to.1 - dy / len * cut)
    };
    let n1 = shorten(a, tip);
    let n2 = shorten(b, tip);
    let mut pb = tiny_skia::PathBuilder::new();
    pb.move_to(a.0, a.1);
    pb.line_to(n1.0, n1.1);
    pb.quad_to(tip.0, tip.1, n2.0, n2.1);
    pb.line_to(b.0, b.1);
    pb.close();
    pb.finish()
}

/// 绕支点旋转的变换，角度单位是度。
pub fn rotate_about(pivot: (f32, f32), degrees: f32) -> Transform {
    Transform::from_translate(-pivot.0, -pivot.1)
        .post_rotate(degrees)
        .post_translate(pivot.0, pivot.1)
}

/// 绕支点纵向缩放的变换。
pub fn squash_about(pivot: (f32, f32), sy: f32) -> Transform {
    Transform::from_translate(-pivot.0, -pivot.1)
        .post_scale(1.0, sy)
        .post_translate(pivot.0, pivot.1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opaque_bounds(f: &Frame) -> Option<(i32, i32, i32, i32)> {
        f.opaque_bounds()
    }

    #[test]
    fn canvas_scales_to_pixels() {
        let cv = Canvas::new(10, 20, 1.5).unwrap();
        assert_eq!(cv.pixel_size(), (15, 30));
        let cv = Canvas::new(10, 20, f32::NAN).unwrap();
        assert_eq!(cv.pixel_size(), (10, 20));
    }

    #[test]
    fn local_transform_runs_before_scale() {
        // 平移 10 个逻辑单位，缩放 3 倍后应落在像素 30 而不是 10 加 30。
        let mut cv = Canvas::new(20, 4, 3.0).unwrap();
        let dot = oval(0.0, 0.0, 1.0, 1.0).unwrap();
        cv.fill(
            &dot,
            Color::from_rgba8(255, 0, 0, 255),
            Transform::from_translate(10.0, 1.0),
        );
        let (l, _, r, _) = opaque_bounds(&cv.into_frame()).unwrap();
        assert!((30..=34).contains(&l) && r <= 34, "bounds {l}..{r}");
    }

    #[test]
    fn mirror_puts_shape_on_the_other_side() {
        let mut cv = Canvas::new(100, 10, 1.0).unwrap();
        let dot = oval(10.0, 2.0, 20.0, 8.0).unwrap();
        cv.fill(
            &dot,
            Color::from_rgba8(255, 0, 0, 255),
            Transform::from_scale(-1.0, 1.0).post_translate(100.0, 0.0),
        );
        let (l, _, r, _) = opaque_bounds(&cv.into_frame()).unwrap();
        assert!(l >= 79 && r <= 90, "bounds {l}..{r}");
    }

    #[test]
    fn clipped_content_follows_clip_transform() {
        // 裁剪形状与内容都平移 50 后，内容要出现在平移后的形状里。
        let mut cv = Canvas::new(100, 10, 1.0).unwrap();
        let clip = oval(0.0, 0.0, 10.0, 10.0).unwrap();
        let t = Transform::from_translate(50.0, 0.0);
        cv.clipped(&clip, t, |layer| {
            let dot = oval(2.0, 2.0, 8.0, 8.0).unwrap();
            layer.fill(
                &dot,
                Color::from_rgba8(255, 0, 0, 255),
                Transform::identity(),
            );
        });
        let f = cv.into_frame();
        let (l, _, r, _) = opaque_bounds(&f).unwrap();
        assert!(l >= 52 && r <= 58, "bounds {l}..{r}");
    }

    #[test]
    fn paths_build_and_pivots_hold() {
        assert!(rounded_rect(0.0, 0.0, 10.0, 10.0, 3.0).is_some());
        // 右在左、下半径超边，都不该 panic。
        assert!(rounded_rect(10.0, 0.0, 0.0, 10.0, 3.0).is_none());
        assert!(rounded_rect(0.0, 0.0, 10.0, 10.0, 99.0).is_some());
        assert!(rounded_tri((0.0, 10.0), (10.0, 10.0), (5.0, 0.0), 2.0).is_some());
        let mut pts = [
            tiny_skia::Point::from_xy(88.0, 120.0),
            tiny_skia::Point::from_xy(88.0, 150.0),
            tiny_skia::Point::from_xy(110.0, 100.0),
        ];
        squash_about((88.0, 150.0), 0.5).map_points(&mut pts[..2]);
        assert_eq!((pts[0].x, pts[0].y), (88.0, 135.0));
        assert_eq!((pts[1].x, pts[1].y), (88.0, 150.0));
        rotate_about((100.0, 100.0), 90.0).map_points(&mut pts[2..]);
        assert!((pts[2].x - 100.0).abs() < 0.01 && (pts[2].y - 110.0).abs() < 0.01);
    }

    #[test]
    fn paint_coverage_blends_source_over() {
        let mut cv = Canvas::new(3, 1, 1.0).unwrap();
        // 底色是预乘的半透明红。
        for px in cv.pixmap.data_mut().chunks_exact_mut(4) {
            px.copy_from_slice(&[128, 0, 0, 128]);
        }
        cv.paint_coverage(
            0,
            0,
            3,
            1,
            &[1.0, 0.5, 0.0],
            Color::from_rgba8(0, 0, 255, 128),
        );
        let px: Vec<[u8; 4]> = cv
            .pixmap
            .data()
            .chunks_exact(4)
            .map(|p| [p[0], p[1], p[2], p[3]])
            .collect();
        // 源是预乘后的 (0, 0, 128, 128)。全覆盖：源 + 底 × (1 − a)；
        // 半覆盖：源 × 0.5 + 底 × (1 − a × 0.5)；零覆盖不动。
        assert_eq!(
            px,
            vec![[64, 0, 128, 192], [96, 0, 64, 160], [128, 0, 0, 128]]
        );
    }

    #[test]
    fn paint_coverage_clips_at_the_edges() {
        let mut cv = Canvas::new(4, 2, 1.0).unwrap();
        let white = Color::from_rgba8(255, 255, 255, 255);
        // 一块 3×3 的左上角伸到画布外，右下角那块 4×4 伸出右边和下边，都只画落在画布里的像素。
        // 覆盖率表比标称的短也不 panic，画到表尾就停。
        cv.paint_coverage(-2, -1, 3, 3, &[1.0; 9], white);
        cv.paint_coverage(3, 1, 4, 4, &[1.0; 16], white);
        cv.paint_coverage(1, 0, 2, 2, &[1.0], white);
        let lit: Vec<(i32, i32)> = (0..8)
            .filter(|i| cv.pixmap.data()[i * 4 + 3] == 255)
            .map(|i| ((i % 4) as i32, (i / 4) as i32))
            .collect();
        assert_eq!(lit, vec![(0, 0), (1, 0), (0, 1), (3, 1)]);
        // NaN 覆盖率与非有限矩形不能抹掉底色或构造出非法路径。
        cv.paint_coverage(0, 0, 1, 1, &[f32::NAN, f32::NEG_INFINITY], Color::BLACK);
        assert_eq!(cv.pixmap.data()[3], 255);
        assert!(rounded_rect(f32::NAN, 0.0, 10.0, 10.0, 2.0).is_none());
        assert!(rounded_rect(0.0, 0.0, 10.0, 10.0, f32::NAN).is_some());
    }

    #[test]
    fn shadow_pixel_rect_tints_only_opaque_pixels_and_keeps_premultiplied() {
        let mut cv = Canvas::new(4, 1, 1.0).unwrap();
        let data = cv.pixmap.data_mut();
        data[0..4].copy_from_slice(&[240, 160, 40, 255]);
        data[4..8].copy_from_slice(&[0, 0, 0, 0]);
        data[8..12].copy_from_slice(&[100, 100, 100, 100]);
        data[12..16].copy_from_slice(&[240, 160, 40, 255]);
        cv.shadow_pixel_rect(0, 0, 3, 1, 0.24);
        let d = cv.pixmap.data();
        let na = d[3];
        assert_eq!(na, 61);
        assert!(d[0] <= na && d[1] <= na && d[2] <= na);
        assert!(d[0] < d[1] && d[1] < d[2], "应偏冷暗色 {:?}", &d[0..4]);
        assert_eq!(&d[4..8], &[0, 0, 0, 0], "透明像素不应被上色");
        assert_eq!(d[11], 24);
        assert_eq!(&d[12..16], &[240, 160, 40, 255], "矩形外像素不应被改动");
        cv.shadow_pixel_rect(0, 0, 1, 1, f32::NAN);
        assert_eq!(cv.pixmap.data()[3], 61);
        let mut overlap = Canvas::new(2, 1, 1.0).unwrap();
        overlap
            .pixmap
            .data_mut()
            .copy_from_slice(&[240, 160, 40, 255, 240, 160, 40, 255]);
        overlap.shadow_pixel_rects(&[(0, 0, 2, 1), (0, 0, 1, 1)], 0.24);
        assert_eq!(overlap.pixmap.data()[3], 61, "重叠矩形不应二次压暗");
        assert_eq!(overlap.pixmap.data()[7], 61);
    }
}
