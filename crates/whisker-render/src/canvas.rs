//! Canvas：tiny-skia 的薄封装。统一线型、路径构造与裁剪，画法代码只管形状与颜色。
//!
//! 变换的执行顺序是：画法给的局部变换、view、缩放到像素。tiny-skia 的 `post_*` 表示后执行，
//! 所以链式调用从左往右读就是执行顺序，和 Skia 同名方法含义相反，拼变换时别凭记忆写。

use tiny_skia::{
    BlendMode, Color, FillRule, FilterQuality, LineCap, LineJoin, Mask, Paint, Pixmap, PixmapPaint,
    Stroke, Transform,
};

use crate::frame::Frame;

/// 单张画布允许的最大边长与总像素上限（32M 像素，约 128 MiB RGBA），防止极大有限值触发 OOM。
const MAX_CANVAS_DIM: u32 = 16_384;
const MAX_CANVAS_PIXELS: u64 = 33_554_432;

fn checked_canvas_size(pw: u32, ph: u32) -> Option<(u32, u32)> {
    let pw = pw.max(1);
    let ph = ph.max(1);
    if pw > MAX_CANVAS_DIM
        || ph > MAX_CANVAS_DIM
        || u64::from(pw) * u64::from(ph) > MAX_CANVAS_PIXELS
    {
        return None;
    }
    Some((pw, ph))
}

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
    /// 建一张逻辑尺寸 `width × height` 的画布。缩放经 `safe_scale` 收拢至 `0.25..=16.0`；超出像素上限返回 `None`。
    pub fn new(width: u32, height: u32, scale: f32) -> Option<Canvas> {
        let scale = whisker_core::geom::safe_scale(scale);
        let pw_f = (f64::from(width) * f64::from(scale)).round().max(1.0);
        let ph_f = (f64::from(height) * f64::from(scale)).round().max(1.0);
        if pw_f > f64::from(MAX_CANVAS_DIM) || ph_f > f64::from(MAX_CANVAS_DIM) {
            return None;
        }
        let (pw, ph) = checked_canvas_size(pw_f as u32, ph_f as u32)?;
        Some(Canvas {
            pixmap: Pixmap::new(pw, ph)?,
            scale,
            view: Transform::identity(),
            scratch: None,
            mask: None,
        })
    }

    /// 建一张精确物理像素尺寸 `pw × ph` 的画布，保留经 `safe_scale` 收拢的逻辑缩放因子；超出上限返回 `None`。
    pub fn new_pixels(pw: u32, ph: u32, scale: f32) -> Option<Canvas> {
        let scale = whisker_core::geom::safe_scale(scale);
        let (pw, ph) = checked_canvas_size(pw, ph)?;
        Some(Canvas {
            pixmap: Pixmap::new(pw, ph)?,
            scale,
            view: Transform::identity(),
            scratch: None,
            mask: None,
        })
    }

    /// 用纯色填满整张画布（用于不透明 UI 背景初始化）。
    pub fn fill_solid(&mut self, color: Color) {
        self.pixmap.fill(color);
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
    /// 腿和身体这种连成一体的部位用它。半透明填充时复用离屏暂存层以 `Source` 合一后再整体叠加，
    /// 避免重叠区 alpha 二次叠加或透出内部描边。
    pub fn outlined_union(
        &mut self,
        paths: &[&tiny_skia::Path],
        fill_color: Color,
        outline_color: Color,
        width: f32,
        t: Transform,
    ) {
        if fill_color.alpha() >= 1.0 {
            for path in paths {
                self.stroke(path, outline_color, width * 2.0, t);
            }
            for path in paths {
                self.fill(path, fill_color, t);
            }
            return;
        }
        let (w, h) = self.pixel_size();
        let Some(mut scratch) = self
            .scratch
            .take()
            .filter(|p| p.width() == w && p.height() == h)
            .or_else(|| Pixmap::new(w, h))
        else {
            return;
        };
        scratch.fill(Color::TRANSPARENT);
        let dev = self.device(t);
        let stroke_paint = Self::paint(outline_color);
        let stroke_style = Self::stroke_style(width * 2.0);
        for path in paths {
            scratch.stroke_path(path, &stroke_paint, &stroke_style, dev, None);
        }
        let mut fill_paint = Self::paint(fill_color);
        fill_paint.blend_mode = BlendMode::Source;
        for path in paths {
            scratch.fill_path(path, &fill_paint, FillRule::Winding, dev, None);
        }
        self.pixmap.draw_pixmap(
            0,
            0,
            scratch.as_ref(),
            &PixmapPaint::default(),
            Transform::identity(),
            None,
        );
        self.scratch = Some(scratch);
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

    /// 将多个像素矩形并集内的非透明像素一次替换为固定淡暗剪影，避免重叠窗口区域被重复压暗。
    pub fn shadow_pixel_rects(&mut self, rects: &[(i32, i32, i32, i32)], alpha_scale: f32) {
        self.shadow_pixel_rects_with_style(rects, alpha_scale, ShadowStyle::Dark);
    }

    /// 按指定窗后阴影样式处理多个像素矩形并集（零屏幕采样，保证不重复叠加）。
    pub fn shadow_pixel_rects_with_style(
        &mut self,
        rects: &[(i32, i32, i32, i32)],
        alpha_scale: f32,
        style: ShadowStyle,
    ) {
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
        match style {
            ShadowStyle::Dark => {
                let data = self.pixmap.data_mut();
                for row in min_y..max_y {
                    let row_start = row * stride;
                    for col in min_x..max_x {
                        if !in_rects(&clipped, col, row) {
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
            ShadowStyle::NeutralHalo => {
                let (pad_x0, pad_y0) = (min_x.saturating_sub(1), min_y.saturating_sub(1));
                let (pad_x1, pad_y1) = ((max_x + 1).min(cw as usize), (max_y + 1).min(ch as usize));
                let (snap_w, snap_h) = (pad_x1 - pad_x0, pad_y1 - pad_y0);
                let mut orig_alpha = vec![0u8; snap_w * snap_h];
                {
                    let src = self.pixmap.data();
                    for sy in 0..snap_h {
                        let row_off = (pad_y0 + sy) * stride;
                        for sx in 0..snap_w {
                            orig_alpha[sy * snap_w + sx] = src[row_off + (pad_x0 + sx) * 4 + 3];
                        }
                    }
                }
                let sample = |x: usize, y: usize| orig_alpha[(y - pad_y0) * snap_w + (x - pad_x0)];
                let halo_scale = (0.32 * (scale / 0.30)).clamp(0.0, 1.0);
                let data = self.pixmap.data_mut();
                for row in min_y..max_y {
                    let row_start = row * stride;
                    for col in min_x..max_x {
                        if !in_rects(&clipped, col, row) {
                            continue;
                        }
                        let a = sample(col, row);
                        let i = row_start + col * 4;
                        if a > 0 {
                            let na = (f32::from(a) * scale).round().clamp(1.0, 255.0);
                            let f = na / 255.0;
                            data[i] = (124.0 * f).round() as u8;
                            data[i + 1] = (130.0 * f).round() as u8;
                            data[i + 2] = (140.0 * f).round() as u8;
                            data[i + 3] = na as u8;
                        } else if halo_scale > 0.0 {
                            let max_nb = [
                                (col > pad_x0).then(|| sample(col - 1, row)),
                                (col + 1 < pad_x1).then(|| sample(col + 1, row)),
                                (row > pad_y0).then(|| sample(col, row - 1)),
                                (row + 1 < pad_y1).then(|| sample(col, row + 1)),
                            ]
                            .into_iter()
                            .flatten()
                            .max()
                            .unwrap_or(0);
                            if max_nb >= crate::frame::HIT_ALPHA_THRESHOLD {
                                let ha = (f32::from(max_nb) * halo_scale).round().clamp(1.0, 255.0);
                                let f = ha / 255.0;
                                data[i] = (228.0 * f).round() as u8;
                                data[i + 1] = (232.0 * f).round() as u8;
                                data[i + 2] = (240.0 * f).round() as u8;
                                data[i + 3] = ha as u8;
                            }
                        }
                    }
                }
            }
        }
    }

    pub fn into_frame(self) -> Frame {
        Frame::from_pixmap(self.pixmap)
    }
}

/// 窗后阴影渲染样式（零屏幕采样，保证跨深浅窗口背景均可辨识）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ShadowStyle {
    /// 经典淡暗剪影：`[20, 24, 30]` @ `0.24`（默认，保持既有 44/44 视觉快照 0-diff）。
    #[default]
    Dark,
    /// 固定中性灰（`[124, 130, 140]` @ `0.30`）叠加 1px 微亮外轮廓（`[228, 232, 240]` @ `0.32`）。
    NeutralHalo,
}

fn in_rects(clipped: &[(usize, usize, usize, usize)], col: usize, row: usize) -> bool {
    clipped
        .iter()
        .any(|&(x0, y0, x1, y1)| col >= x0 && col < x1 && row >= y0 && row < y1)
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
mod tests;
