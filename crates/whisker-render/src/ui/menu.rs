//! macOS 15 风格自绘弹出菜单：排版、命中测试、屏幕工作区防溢出定位与逐像素 alpha 渲染。

mod text_fit;

pub(super) use text_fit::fit_single_line;

use crate::{
    canvas::Canvas,
    frame::Frame,
    text::{self, Font},
};

use super::{
    SEQUOIA, Theme, UiRect, hairline,
    primitives::{
        ShadowSpec, draw_checkmark, draw_divider, draw_outer_shadow, draw_rounded_fill,
        draw_rounded_stroke,
    },
    rgba_color, safe_scale, with_alpha,
};

/// 投影留白（逻辑像素），确保外扩柔和投影不被分层窗口裁切。
pub const SHADOW_PAD_X: f32 = 16.0;
pub const SHADOW_PAD_TOP: f32 = 10.0;
pub const SHADOW_PAD_BOTTOM: f32 = 22.0;

/// 默认菜单底板不透明度（`204/255`，80%）。
pub const DEFAULT_BG_ALPHA: u8 = SEQUOIA.menu_bg[3];
/// 默认菜单逻辑字号与允许调节区间。
pub const DEFAULT_FONT_SIZE: f32 = 17.0;
pub const MIN_FONT_SIZE: f32 = 10.0;
pub const MAX_FONT_SIZE: f32 = 22.0;

const PANEL_INSET_X: f32 = 5.0;
const PANEL_INSET_Y: f32 = 5.0;
const BASE_CHECK_COL_W: f32 = 18.0;
const BASE_CHECK_SIZE: f32 = 8.2;
const TEXT_PAD_L: f32 = 10.0;
const TEXT_PAD_R: f32 = 18.0;
const MIN_PANEL_W: f32 = 164.0;
const MAX_PANEL_W: f32 = 340.0;

/// 弹出菜单运行时渲染外观参数。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MenuStyle {
    /// 底板纯 alpha 不透明度（0..=255，默认 204，即 80%）。
    pub bg_alpha: u8,
    /// 菜单文字逻辑字号（默认 17.0，行高与分隔线高度随字号等比联动）。
    pub font_size: f32,
}

impl Default for MenuStyle {
    fn default() -> Self {
        Self {
            bg_alpha: DEFAULT_BG_ALPHA,
            font_size: DEFAULT_FONT_SIZE,
        }
    }
}

impl MenuStyle {
    /// 规范化字号到有限安全区间，防止异常值撑爆菜单尺寸。
    pub fn sanitized(self) -> Self {
        let font_size = if self.font_size.is_finite() && self.font_size > 0.0 {
            self.font_size.clamp(MIN_FONT_SIZE, MAX_FONT_SIZE)
        } else {
            DEFAULT_FONT_SIZE
        };
        Self {
            bg_alpha: self.bg_alpha,
            font_size,
        }
    }
}

/// 解析后的菜单项。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MenuItem<'a> {
    pub label: &'a str,
    pub checked: bool,
    pub separator: bool,
    pub enabled: bool,
}

/// 将 `Surface::popup_menu` 约定字符串列表解析为菜单项（`"-"` 分隔线、`"[x] "` 勾选前缀）。
pub fn parse_items<'a>(raw: &'a [&'a str]) -> Vec<MenuItem<'a>> {
    raw.iter()
        .map(|item| {
            if *item == "-" {
                MenuItem {
                    label: "",
                    checked: false,
                    separator: true,
                    enabled: false,
                }
            } else if let Some(label) = item.strip_prefix("[x] ") {
                MenuItem {
                    label,
                    checked: true,
                    separator: false,
                    enabled: true,
                }
            } else {
                MenuItem {
                    label: item,
                    checked: false,
                    separator: false,
                    enabled: true,
                }
            }
        })
        .collect()
}

/// 弹出菜单逻辑排版结果。
#[derive(Debug, Clone, PartialEq)]
pub struct MenuLayout {
    pub canvas_w: f32,
    pub canvas_h: f32,
    pub panel: UiRect,
    pub item_rects: Vec<Option<UiRect>>,
    /// 所有非分隔项（含禁用项）的绘制矩形，用于渲染文案；命中测试仍只看 `item_rects`。
    pub row_rects: Vec<Option<UiRect>>,
    pub separator_ys: Vec<f32>,
    pub has_check_col: bool,
    pub font_size: f32,
    pub item_h: f32,
    pub check_col_w: f32,
    pub check_size: f32,
    pub max_panel_w: f32,
}

impl MenuLayout {
    /// 按默认字号（17.0）与给定字体计算逻辑尺寸与命中矩形。
    pub fn compute(items: &[MenuItem<'_>], font: &Font) -> Self {
        Self::compute_with_style(items, font, MenuStyle::default())
    }

    /// 按指定字体与 `MenuStyle` 计算逻辑尺寸：行高与分隔线高度随字号等比联动，
    /// 并在超长文案下自动扩展安全宽度避免截断。
    pub fn compute_with_style(items: &[MenuItem<'_>], font: &Font, style: MenuStyle) -> Self {
        let st = style.sanitized();
        let item_h = (st.font_size * 1.46).round().clamp(18.0, 32.0);
        let sep_h = (item_h * 0.41).round().clamp(7.0, 12.0);
        let check_col_w = BASE_CHECK_COL_W;
        let check_size = BASE_CHECK_SIZE;
        let max_panel_w = MAX_PANEL_W;

        let has_check_col = items.iter().any(|it| it.checked);
        let left_lead = if has_check_col {
            PANEL_INSET_X + check_col_w + 4.0
        } else {
            PANEL_INSET_X + TEXT_PAD_L
        };
        let mut base_text_w: f32 = 0.0;
        let mut actual_text_w: f32 = 0.0;
        for it in items {
            if !it.separator {
                let base_lay = text::layout(font, DEFAULT_FONT_SIZE, it.label, max_panel_w);
                base_text_w = base_text_w.max(base_lay.width);
                let cur_lay = text::layout(font, st.font_size, it.label, max_panel_w);
                actual_text_w = actual_text_w.max(cur_lay.width);
            }
        }
        let base_w = (left_lead + base_text_w.ceil() + TEXT_PAD_R + PANEL_INSET_X)
            .clamp(MIN_PANEL_W, max_panel_w);
        let needed_w = left_lead + actual_text_w.ceil() + TEXT_PAD_R + PANEL_INSET_X;
        let panel_w = base_w.max(needed_w).clamp(MIN_PANEL_W, max_panel_w);

        let mut y = SHADOW_PAD_TOP + PANEL_INSET_Y;
        let mut item_rects = Vec::with_capacity(items.len());
        let mut row_rects = Vec::with_capacity(items.len());
        let mut separator_ys = Vec::new();
        for it in items {
            if it.separator {
                separator_ys.push(y + sep_h * 0.5);
                item_rects.push(None);
                row_rects.push(None);
                y += sep_h;
            } else {
                let r = UiRect::new(
                    SHADOW_PAD_X + PANEL_INSET_X,
                    y,
                    panel_w - PANEL_INSET_X * 2.0,
                    item_h,
                );
                row_rects.push(Some(r));
                item_rects.push(it.enabled.then_some(r));
                y += item_h;
            }
        }
        let panel_h = (y + PANEL_INSET_Y - SHADOW_PAD_TOP).max(PANEL_INSET_Y * 2.0 + 4.0);
        let panel = UiRect::new(SHADOW_PAD_X, SHADOW_PAD_TOP, panel_w, panel_h);
        Self {
            canvas_w: panel_w + SHADOW_PAD_X * 2.0,
            canvas_h: panel_h + SHADOW_PAD_TOP + SHADOW_PAD_BOTTOM,
            panel,
            item_rects,
            row_rects,
            separator_ys,
            has_check_col,
            font_size: st.font_size,
            item_h,
            check_col_w,
            check_size,
            max_panel_w,
        }
    }

    /// 精确物理像素尺寸。
    pub fn pixel_size(&self, scale: f32) -> (u32, u32) {
        let s = safe_scale(scale);
        (
            (self.canvas_w * s).ceil().max(1.0) as u32,
            (self.canvas_h * s).ceil().max(1.0) as u32,
        )
    }

    /// 命中测试（输入为相对整个画布左上角的逻辑像素坐标）。
    pub fn hit_test(&self, lx: f32, ly: f32) -> Option<usize> {
        self.item_rects
            .iter()
            .position(|rect| rect.is_some_and(|r| r.contains(lx, ly)))
    }

    /// 第一个可选菜单项下标。
    pub fn first_enabled(&self) -> Option<usize> {
        self.item_rects.iter().position(Option::is_some)
    }

    /// 最后一个可选菜单项下标。
    pub fn last_enabled(&self) -> Option<usize> {
        self.item_rects.iter().rposition(Option::is_some)
    }

    /// 键盘上下步进选中项，自动跳过分隔线并循环回绕。
    pub fn step_enabled(&self, current: Option<usize>, delta: i32) -> Option<usize> {
        let enabled: Vec<usize> = self
            .item_rects
            .iter()
            .enumerate()
            .filter_map(|(i, r)| r.map(|_| i))
            .collect();
        if enabled.is_empty() {
            return None;
        }
        match current.and_then(|cur| enabled.iter().position(|&i| i == cur)) {
            None => {
                if delta >= 0 {
                    enabled.first().copied()
                } else {
                    enabled.last().copied()
                }
            }
            Some(pos) => {
                let len = enabled.len() as isize;
                let next = (pos as isize + delta as isize).rem_euclid(len) as usize;
                enabled.get(next).copied()
            }
        }
    }

    /// 计算画布左上角在虚拟屏幕上的物理坐标，使可见菜单主体贴近光标且不越出目标显示器工作区。
    /// `work` 为 `[left, top, right, bottom]`（物理像素）。
    pub fn place_in_work_area(
        &self,
        cursor_x: i32,
        cursor_y: i32,
        work: [i32; 4],
        scale: f32,
    ) -> (i32, i32) {
        let s = safe_scale(scale);
        let pad_l = (self.panel.x * s).round() as i32;
        let pad_t = (self.panel.y * s).round() as i32;
        let panel_w = (self.panel.w * s).ceil() as i32;
        let panel_h = (self.panel.h * s).ceil() as i32;
        let edge = (4.0 * s).round() as i32;
        let gap = (2.0 * s).round() as i32;
        let [wl, wt, wr, wb] = work;

        let min_px = wl.saturating_add(edge);
        let max_px = wr.saturating_sub(edge).saturating_sub(panel_w).max(min_px);
        let mut px = cursor_x.saturating_add(gap);
        if px.saturating_add(panel_w) > wr.saturating_sub(edge) {
            px = cursor_x.saturating_sub(panel_w).saturating_sub(gap);
        }
        px = px.clamp(min_px, max_px);

        let min_py = wt.saturating_add(edge);
        let max_py = wb.saturating_sub(edge).saturating_sub(panel_h).max(min_py);
        let mut py = cursor_y.saturating_add(gap);
        if py.saturating_add(panel_h) > wb.saturating_sub(edge) {
            py = cursor_y.saturating_sub(panel_h).saturating_sub(gap);
        }
        py = py.clamp(min_py, max_py);

        (px.saturating_sub(pad_l), py.saturating_sub(pad_t))
    }
}

/// 弹出菜单渲染参数（收拢交互态、缩放、主题、样式、合成加粗与高斯模糊背板）。
#[derive(Debug, Clone, Copy)]
pub struct MenuRender<'a> {
    pub hovered: Option<usize>,
    pub pressed: Option<usize>,
    pub scale: f32,
    pub theme: &'a Theme,
    pub style: MenuStyle,
    /// 单文件字体无匹配字重时的克制合成加粗强度（`0.0..=1.0`，`0.0` 为关闭）。
    pub embolden: f32,
    /// 可选的已模糊桌面背板（尺寸须与 `layout.pixel_size(scale)` 一致）。
    pub backdrop: Option<&'a Frame>,
}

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

/// 渲染 macOS 15 弹出菜单（外扩镂空投影、纯 alpha 半透明圆角底板、内高光细边、分隔线与胶囊选中态）。
pub fn render_menu(
    items: &[MenuItem<'_>],
    layout: &MenuLayout,
    font: &Font,
    opts: MenuRender<'_>,
) -> Option<Frame> {
    let s = safe_scale(opts.scale);
    let st = opts.style.sanitized();
    let theme = opts.theme;
    let dark = theme.is_dark();
    let (pw, ph) = layout.pixel_size(s);
    let mut cv = Canvas::new_pixels(pw, ph, s)?;
    let panel = layout.panel;
    let rad = theme.radius_menu;
    let hl = hairline(s);

    // 投影挖空面板内区，避免调低 bg_alpha 做纯 alpha 半透明时底影渗入面板发灰。
    draw_outer_shadow(
        &mut cv,
        panel,
        rad,
        &[
            ShadowSpec {
                layers: 8,
                spread: 11.5,
                offset_y: 6.5,
                max_alpha: if dark { 0.44 } else { 0.24 },
            },
            ShadowSpec {
                layers: 2,
                spread: 1.5,
                offset_y: 1.0,
                max_alpha: if dark { 0.28 } else { 0.14 },
            },
        ],
    );

    if let Some(bg) = opts.backdrop
        && bg.width == pw
        && bg.height == ph
        && let Some(sz) = tiny_skia::IntSize::from_wh(pw, ph)
        && let Some(pm) = tiny_skia::Pixmap::from_vec(bg.rgba.clone(), sz)
        && let Some(clip) =
            crate::canvas::rounded_rect(panel.x, panel.y, panel.right(), panel.bottom(), rad)
    {
        cv.clipped(&clip, tiny_skia::Transform::identity(), |layer| {
            layer.paste(&pm, 0.0, 0.0);
        });
    }
    draw_rounded_fill(&mut cv, panel, rad, with_alpha(theme.menu_bg, st.bg_alpha));
    let inner = UiRect::new(
        panel.x + hl,
        panel.y + hl,
        panel.w - hl * 2.0,
        panel.h - hl * 2.0,
    );
    draw_rounded_stroke(
        &mut cv,
        inner,
        (rad - hl).max(1.0),
        hl,
        theme.menu_inner_rim,
    );
    draw_rounded_stroke(&mut cv, panel, rad, hl, theme.menu_border);

    let sep_l = panel.x + PANEL_INSET_X + 9.0;
    let sep_r = panel.right() - PANEL_INSET_X - 9.0;
    for &sy in &layout.separator_ys {
        draw_divider(&mut cv, sep_l, sep_r, sy, theme);
    }

    let text_x = if layout.has_check_col {
        panel.x + PANEL_INSET_X + layout.check_col_w + 4.0
    } else {
        panel.x + PANEL_INSET_X + TEXT_PAD_L
    };
    let check_cx = panel.x + PANEL_INSET_X + layout.check_col_w * 0.55;
    let check_stroke = 1.85;

    for (idx, it) in items.iter().enumerate() {
        let Some(rect) = layout.row_rects.get(idx).copied().flatten() else {
            continue;
        };
        let is_pressed = opts.pressed == Some(idx);
        let is_hovered = opts.hovered == Some(idx);
        let active = it.enabled && (is_hovered || is_pressed);
        if active {
            let pill = if is_pressed {
                theme.accent_pressed
            } else {
                theme.accent
            };
            draw_rounded_fill(&mut cv, rect, theme.radius_menu_item, pill);
        }
        let fg = if !it.enabled {
            theme.text_disabled
        } else if active {
            theme.text_on_accent
        } else {
            theme.text_primary
        };
        if it.checked {
            draw_checkmark(
                &mut cv,
                check_cx,
                rect.y + rect.h * 0.52,
                layout.check_size,
                check_stroke,
                fg,
            );
        }
        let max_text_w = (rect.right() - text_x - TEXT_PAD_R).max(1.0);
        let tlay = fit_single_line(font, layout.font_size, it.label, max_text_w);
        let ty = rect.y + (rect.h - tlay.line_height / 1.3) * 0.5 - 1.0;
        text::draw_weighted(
            &mut cv,
            font,
            &tlay,
            (text_x, ty),
            rgba_color(fg),
            opts.embolden,
        );
    }

    Some(cv.into_frame())
}
