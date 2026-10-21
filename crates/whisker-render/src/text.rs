//! 文字：用系统字体把一段话排成行再栅格化。逐字符排版，中文够用，不做连写与复杂断词。
//! 栅格化按画布的像素缩放来做，所以放大后边缘依然清晰。

use std::io::{self, ErrorKind, Read};

use ab_glyph::{Font as _, FontRef, PxScale, ScaleFont};
use memmap2::{Mmap, MmapOptions};
use tiny_skia::{Color, Pixmap, Transform};

use crate::canvas::Canvas;

enum FontData {
    /// 只读系统字体的内存映射（如微软雅黑 18.8 MB），按需换入并与他进程共享文件页。
    Mmap(Mmap),
    /// 读入堆内存的不可变字节副本，用于用户可写目录，避免 `mmap` 期间原地覆写触发 UB。
    Owned(Vec<u8>),
}

pub struct Font {
    data: FontData,
    /// ttc 合集里第几个字面，普通字体是 0。
    index: u32,
}

impl Font {
    /// 以内存映射打开只读系统字体。`index` 是 ttc 合集里第几个字面，普通字体填 0。
    pub fn open(path: &str, index: u32) -> io::Result<Font> {
        let file = std::fs::File::open(path)?;
        // SAFETY: 调用方须保证文件位于只读系统字体目录且映射期间不会被原地改写；
        // 系统更新字体是换文件而非原地覆写。用户可写目录请改用 `Font::open_owned`。
        let data = unsafe { MmapOptions::new().map(&file)? };
        Self::from_data(FontData::Mmap(data), path, index)
    }

    /// 带体积上限地将字体文件完整读入堆内存，适用于用户可写目录（不依赖 `mmap` 不可变前提）。
    pub fn open_owned(path: &str, index: u32, max_bytes: u64) -> io::Result<Font> {
        let file = std::fs::File::open(path)?;
        let meta = file.metadata()?;
        if !meta.is_file() {
            return Err(io::Error::new(ErrorKind::InvalidInput, "不是普通文件"));
        }
        let too_big = || io::Error::new(ErrorKind::InvalidData, format!("超过上限 {max_bytes}B"));
        if meta.len() > max_bytes {
            return Err(too_big());
        }
        let mut buf = Vec::with_capacity(meta.len().min(max_bytes).min(64 << 20) as usize);
        let mut limited = file.take(max_bytes.saturating_add(1));
        limited.read_to_end(&mut buf)?;
        if buf.len() as u64 > max_bytes {
            return Err(too_big());
        }
        Self::from_data(FontData::Owned(buf), path, index)
    }

    fn from_data(data: FontData, path: &str, index: u32) -> io::Result<Font> {
        let f = Font { data, index };
        FontRef::try_from_slice_and_index(f.bytes(), index)
            .map_err(|e| io::Error::other(format!("{path} 解析不出字面：{e}")))?;
        Ok(f)
    }

    fn bytes(&self) -> &[u8] {
        match &self.data {
            FontData::Mmap(m) => m,
            FontData::Owned(v) => v,
        }
    }

    /// 此刻的字面。打开时验过，重建只读一遍表目录。
    fn font(&self) -> FontRef<'_> {
        FontRef::try_from_slice_and_index(self.bytes(), self.index).expect("打开时验证过字面")
    }

    /// 按候选表找第一个能加载的中文字体。Windows 是微软雅黑，macOS 是冬青黑体或苹方。
    pub fn load_system() -> io::Result<Font> {
        const CANDIDATES: &[(&str, u32)] = &[
            (r"C:\Windows\Fonts\msyh.ttc", 0),
            (r"C:\Windows\Fonts\msyhbd.ttc", 0),
            (r"C:\Windows\Fonts\simhei.ttf", 0),
            (r"C:\Windows\Fonts\Deng.ttf", 0),
            ("/System/Library/Fonts/Hiragino Sans GB.ttc", 0),
            ("/System/Library/Fonts/STHeiti Medium.ttc", 0),
            ("/System/Library/Fonts/PingFang.ttc", 0),
            ("/System/Library/Fonts/Supplemental/Arial Unicode.ttf", 0),
        ];
        let mut last: Option<io::Error> = None;
        for (path, index) in CANDIDATES {
            match Font::open(path, *index) {
                Ok(font) => return Ok(font),
                Err(e) => last = Some(e),
            }
        }
        Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!(
                "找不到可用的中文字体：{}",
                last.map(|e| e.to_string()).unwrap_or_default()
            ),
        ))
    }
}

/// 字体里有没有这个字。没有的字画出来是方框，开箱刻名字前要先问一句。
/// 不少字体里空白没有字形，问之前把空白跳过。
pub fn has_glyph(font: &Font, ch: char) -> bool {
    font.font().glyph_id(ch).0 != 0
}

/// 排好版的一段话。尺寸单位是逻辑像素。
#[derive(Debug, Clone, PartialEq)]
pub struct Layout {
    pub lines: Vec<String>,
    /// 最宽一行的宽度。
    pub width: f32,
    pub height: f32,
    /// 字号。
    pub size: f32,
    pub line_height: f32,
    /// 第一行基线离顶部的距离。
    pub ascent: f32,
}

/// 把 `text` 排进宽度不超过 `max_width` 的版面。`\n` 强制换行，其余按宽度折行。
pub fn layout(font: &Font, size: f32, text: &str, max_width: f32) -> Layout {
    if !size.is_finite() || size <= 0.0 {
        return Layout {
            lines: Vec::new(),
            width: 0.0,
            height: 0.0,
            size: 0.0,
            line_height: 0.0,
            ascent: 0.0,
        };
    }
    let face = font.font();
    let scaled = face.as_scaled(PxScale { x: size, y: size });
    let line_height = (scaled.ascent() - scaled.descent()) * 1.3;
    let advance = |ch: char| scaled.h_advance(scaled.font.glyph_id(ch));
    let mut lines = Vec::new();
    for paragraph in text.split('\n') {
        wrap_paragraph(paragraph, max_width, advance, &mut lines);
    }
    let width = lines
        .iter()
        .map(|line| line.chars().map(advance).sum::<f32>())
        .fold(0.0, f32::max)
        .min(max_width.max(0.0));
    Layout {
        height: line_height * lines.len() as f32,
        lines,
        width,
        size,
        line_height,
        ascent: scaled.ascent(),
    }
}

fn wrap_paragraph(
    paragraph: &str,
    max_width: f32,
    advance: impl Fn(char) -> f32,
    lines: &mut Vec<String>,
) {
    // Windows 风格的换行把 `\r` 留在上一行末尾，它有字宽，不去掉气泡会凭空宽出一截。
    let paragraph = paragraph.strip_suffix('\r').unwrap_or(paragraph);
    let chars: Vec<char> = paragraph.chars().collect();
    // 整段只有空格也算一行空行，与空段落一样，不然 `a\n  \nb` 会少一行。
    if chars.is_empty() || chars.iter().all(|c| *c == ' ') {
        lines.push(String::new());
        return;
    }
    let mut start = 0usize;
    while start < chars.len() {
        // 行首不留空格。
        while start < chars.len() && chars[start] == ' ' {
            start += 1;
        }
        if start >= chars.len() {
            break;
        }
        let mut end = start;
        let mut width = 0.0;
        let mut last_break = None;
        while end < chars.len() {
            let w = advance(chars[end]);
            if end > start && width + w > max_width {
                break;
            }
            width += w;
            end += 1;
            // 下一个字符前可以换行：CJK 随处可断，西文只在空格之后断；收尾标点不能打头。
            let next = chars.get(end).copied();
            let after_space = chars[end - 1] == ' ';
            if next.is_some_and(|c| is_break_before(c) || (after_space && !is_closing(c))) {
                last_break = Some(end);
            }
        }
        let cut = if end >= chars.len() {
            end
        } else if chars[end] == ' ' {
            // 放不下的是个空格：断在它后面，下一行从再往后一个字开始。
            end + 1
        } else {
            last_break.filter(|b| *b > start).unwrap_or(end)
        };
        // 行尾的空格看不见却占宽度，不进版面，气泡才不会被撑宽。
        lines.push(
            chars[start..cut]
                .iter()
                .collect::<String>()
                .trim_end_matches(' ')
                .to_string(),
        );
        start = cut;
    }
}

/// 收尾的标点，不能出现在一行的开头。
fn is_closing(c: char) -> bool {
    "，。！？、：；）」』…,.!?)]".contains(c)
}

/// 这个字前面能不能换行。CJK 随处可断，收尾标点除外。
fn is_break_before(c: char) -> bool {
    !is_closing(c)
        && matches!(c as u32, 0x2E80..=0x9FFF | 0xF900..=0xFAFF | 0xFE30..=0xFE4F | 0xFF00..=0xFFEF)
}

/// 把排好的字画到画布上。`origin` 是版面左上角的逻辑坐标。
pub fn draw(cv: &mut Canvas, font: &Font, layout: &Layout, origin: (f32, f32), color: Color) {
    draw_weighted(cv, font, layout, origin, color, 0.0);
}

/// 按克制水平扩笔强度绘制文字（`embolden` 在 `0.0..=1.0`，为 `0.0` 时与 `draw` 像素一致）。
pub fn draw_weighted(
    cv: &mut Canvas,
    font: &Font,
    layout: &Layout,
    origin: (f32, f32),
    color: Color,
    embolden: f32,
) {
    let s = if embolden.is_finite() && embolden > 0.01 {
        embolden.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let mut buf = Vec::new();
    for_each_glyph(font, layout, origin, cv.scale(), |px, py, w, h, cov| {
        let Some(ow) = (s > 0.0).then(|| w.checked_add(1)).flatten() else {
            return cv.paint_coverage(px, py, w, h, cov, color);
        };
        let Some(len) = (ow as usize).checked_mul(h as usize) else {
            return;
        };
        buf.clear();
        buf.resize(len, 0.0);
        for (src, dst) in cov
            .chunks_exact(w as usize)
            .zip(buf.chunks_exact_mut(ow as usize))
        {
            let mut prev = 0.0f32;
            for (x, slot) in dst.iter_mut().enumerate() {
                let cur = src.get(x).copied().unwrap_or(0.0);
                *slot = (cur + prev * s * (1.0 - cur)).min(1.0);
                prev = cur;
            }
        }
        cv.paint_coverage(px, py, ow, h, &buf, color);
    });
}

/// 与 `draw` 一样，但字再经过逻辑坐标系的变换 `t`，跟着道具转、压扁、挪动。
/// `t` 作用在字已经按 `origin` 落位之后。
pub fn draw_t(
    cv: &mut Canvas,
    font: &Font,
    layout: &Layout,
    origin: (f32, f32),
    color: Color,
    t: Transform,
) {
    let scale = cv.scale();
    // 字形是按像素栅格化的。同一个几何变换，换成直接作用在这份像素上，效果才与形状一致。
    let t_px = to_pixel(t, scale);
    if !t_px.is_finite() {
        return;
    }
    for_each_glyph(
        font,
        layout,
        origin,
        scale,
        |px, py, width, height, coverage| {
            let Some(mut stamp) = Pixmap::new(width, height) else {
                return;
            };
            // 覆盖率就是这一个像素格的不透明度，颜色乘上它，直接写进预乘像素。
            let alpha = color.alpha();
            for (slot, value) in stamp
                .data_mut()
                .chunks_exact_mut(4)
                .zip(coverage)
                .filter(|(_, c)| c.is_finite() && **c > 0.0)
            {
                let a = alpha * value.min(1.0);
                for (channel, part) in
                    slot.iter_mut()
                        .zip([color.red(), color.green(), color.blue()])
                {
                    *channel = (part * a * 255.0).round().clamp(0.0, 255.0) as u8;
                }
                slot[3] = (a * 255.0).round().clamp(0.0, 255.0) as u8;
            }
            cv.paste_px_with(&stamp, px, py, t_px);
        },
    );
}

/// 把像素坐标上的 `t` 换算成作用在同一份像素上的等价变换：像素先折回逻辑坐标，
/// 过一遍 `t`，再放大回像素。执行顺序就是书写的从左到右。
fn to_pixel(t: Transform, scale: f32) -> Transform {
    Transform::from_scale(1.0 / scale, 1.0 / scale)
        .post_concat(t)
        .post_concat(Transform::from_scale(scale, scale))
}

/// 逐个字形栅格化，交出它在像素坐标里的左上角、尺寸与覆盖率。
/// 空白或者根本画不出来的字不交。
fn for_each_glyph(
    font: &Font,
    layout: &Layout,
    origin: (f32, f32),
    scale: f32,
    mut emit: impl FnMut(i32, i32, u32, u32, &[f32]),
) {
    if !layout.size.is_finite() || layout.size <= 0.0 || !scale.is_finite() || scale <= 0.0 {
        return;
    }
    // 字形按像素尺寸栅格化，位置也换算到像素，缩小放大都清晰。
    let glyph_scale = PxScale {
        x: layout.size * scale,
        y: layout.size * scale,
    };
    let face = font.font();
    let scaled = face.as_scaled(glyph_scale);
    // 复用单个覆盖率缓冲，避免逐字形重复分配堆内存。
    let mut coverage: Vec<f32> = Vec::new();
    // 落位只乘画布的缩放。字形的缩放管的是字有多大，不能再乘到位置上。
    let mut baseline = (origin.1 + layout.ascent) * scale;
    for line in &layout.lines {
        let mut x = origin.0 * scale;
        for ch in line.chars() {
            let id = scaled.font.glyph_id(ch);
            if let Some(glyph) = scaled.font.outline_glyph(ab_glyph::Glyph {
                id,
                scale: glyph_scale,
                position: ab_glyph::point(x, baseline),
            }) {
                let bounds = glyph.px_bounds();
                let width = bounds.width().ceil().max(0.0) as u32;
                let height = bounds.height().ceil().max(0.0) as u32;
                let Some(len) = (width as usize).checked_mul(height as usize) else {
                    x += scaled.h_advance(id);
                    continue;
                };
                if len > 0 {
                    coverage.clear();
                    coverage.resize(len, 0.0);
                    glyph.draw(|gx, gy, c| {
                        if let Some(slot) =
                            coverage.get_mut(gy as usize * width as usize + gx as usize)
                        {
                            *slot = c;
                        }
                    });
                    emit(
                        bounds.min.x.floor() as i32,
                        bounds.min.y.floor() as i32,
                        width,
                        height,
                        &coverage,
                    );
                }
            }
            x += scaled.h_advance(id);
        }
        baseline += layout.line_height * scale;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn where_text_lands_does_not_depend_on_its_size() {
        // 回归：落位曾经多乘了一次字号，所有气泡里的字都飞出了气泡。
        let Ok(font) = Font::load_system() else {
            return;
        };
        let small = layout(&font, 6.0, "喵", 200.0);
        let big = layout(&font, 24.0, "喵", 200.0);
        let left = |laid: &Layout| {
            let mut cv = Canvas::new(192, 192, 1.0).unwrap();
            draw(&mut cv, &font, laid, (40.0, 100.0), Color::BLACK);
            let (l, _, r, _) = cv.into_frame().opaque_bounds().unwrap();
            (l, r)
        };
        // 同一个落位，字号只管字有多大。小字离左边近一点，大字的身位宽一点，左边界都在 40 附近。
        let (sl, sr) = left(&small);
        let (bl, br) = left(&big);
        assert!((sl - 40).abs() <= 3 && (bl - 40).abs() <= 3, "{sl} {bl}");
        assert!(br - bl > (sr - sl) * 2, "小 {sl}..{sr} 大 {bl}..{br}");
    }

    #[test]
    fn transformed_text_follows_its_transform() {
        let Ok(font) = Font::load_system() else {
            return;
        };
        let laid = layout(&font, 14.0, "喵星寄", 200.0);
        let bounds = |t: Transform| {
            let mut cv = Canvas::new(192, 192, 2.0).unwrap();
            draw_t(&mut cv, &font, &laid, (40.0, 60.0), Color::BLACK, t);
            cv.into_frame().opaque_bounds().unwrap()
        };
        let plain = bounds(Transform::identity());
        let moved = bounds(Transform::from_translate(9.0, 5.0));
        // 平移的是逻辑坐标，画布放大两倍，像素上就是 18 和 10。
        assert!(
            (moved.0 - plain.0 - 18).abs() <= 1 && (moved.1 - plain.1 - 10).abs() <= 1,
            "{plain:?} {moved:?}"
        );
        let zoomed = bounds(Transform::from_scale(2.0, 2.0));
        // 绕原点放大两倍，离原点越远挪得越多，所以每个边界都是原来的两倍。
        assert!(
            (zoomed.0 - plain.0 * 2).abs() <= 2 && (zoomed.1 - plain.1 * 2).abs() <= 2,
            "{plain:?} {zoomed:?}"
        );
    }

    /// 改成逐字形之前的 `draw`，原样留着当对照。
    fn draw_before_the_split(
        cv: &mut Canvas,
        font: &Font,
        layout: &Layout,
        origin: (f32, f32),
        color: Color,
    ) {
        let s = cv.scale();
        let scale = PxScale {
            x: layout.size * s,
            y: layout.size * s,
        };
        let face = font.font();
        let scaled = face.as_scaled(scale);
        let mut baseline = (origin.1 + layout.ascent) * s;
        for line in &layout.lines {
            let mut x = origin.0 * s;
            for ch in line.chars() {
                let id = scaled.font.glyph_id(ch);
                if let Some(glyph) = scaled.font.outline_glyph(ab_glyph::Glyph {
                    id,
                    scale,
                    position: ab_glyph::point(x, baseline),
                }) {
                    let bounds = glyph.px_bounds();
                    let width = bounds.width().ceil().max(0.0) as u32;
                    let height = bounds.height().ceil().max(0.0) as u32;
                    let mut coverage = vec![0.0; (width * height) as usize];
                    glyph.draw(|gx, gy, c| {
                        if let Some(slot) =
                            coverage.get_mut(gy as usize * width as usize + gx as usize)
                        {
                            *slot = c;
                        }
                    });
                    cv.paint_coverage(
                        bounds.min.x.floor() as i32,
                        bounds.min.y.floor() as i32,
                        width,
                        height,
                        &coverage,
                        color,
                    );
                }
                x += scaled.h_advance(id);
            }
            baseline += layout.line_height * s;
        }
    }

    #[test]
    fn draw_is_pixel_identical_to_before_the_split() {
        let Ok(font) = Font::load_system() else {
            return;
        };
        for (size, text, max_width) in [
            (14.0, "喵星寄", 200.0),
            (11.0, "今天天气不错，我们去公园吧。", 64.0),
            (11.0, "hello  world\n second line ", 50.0),
            (9.0, " ", 50.0),
        ] {
            let laid = layout(&font, size, text, max_width);
            for (canvas_scale, origin, color) in [
                (1.0, (40.0, 100.0), Color::BLACK),
                (2.0, (12.3, 7.8), Color::from_rgba8(255, 240, 210, 200)),
                (1.5, (-6.0, 60.0), Color::from_rgba8(122, 78, 18, 255)),
            ] {
                let render = |f: fn(&mut Canvas, &Font, &Layout, (f32, f32), Color)| {
                    let mut cv = Canvas::new(192, 192, canvas_scale).unwrap();
                    f(&mut cv, &font, &laid, origin, color);
                    cv.into_frame().rgba
                };
                assert_eq!(
                    render(draw),
                    render(draw_before_the_split),
                    "{text} {canvas_scale}"
                );
            }
        }
    }

    #[test]
    fn a_transform_that_is_not_finite_draws_nothing_and_does_not_panic() {
        let Ok(font) = Font::load_system() else {
            return;
        };
        let laid = layout(&font, 14.0, "喵", 200.0);
        let mut cv = Canvas::new(64, 64, 2.0).unwrap();
        draw_t(
            &mut cv,
            &font,
            &laid,
            (10.0, 10.0),
            Color::BLACK,
            Transform::from_translate(f32::NAN, f32::INFINITY),
        );
        assert!(cv.into_frame().opaque_bounds().is_none());
    }

    /// 测试环境不一定有中文字体，排版逻辑用假字宽验证。
    fn fake_layout(text: &str, max_width: f32) -> Vec<String> {
        let mut lines = Vec::new();
        for paragraph in text.split('\n') {
            wrap_paragraph(
                paragraph,
                max_width,
                |c| if c == ' ' { 3.0 } else { 10.0 },
                &mut lines,
            );
        }
        lines
    }

    #[test]
    fn cjk_breaks_anywhere_except_before_punctuation() {
        assert_eq!(
            fake_layout("今天天气不错我们去公园吧", 60.0),
            vec!["今天天气不错", "我们去公园吧"]
        );
        // 句号不能打头，所以“吧”被一起带到下一行。
        assert_eq!(
            fake_layout("今天天气不错我们去公园吧。", 60.0),
            vec!["今天天气不错", "我们去公园", "吧。"]
        );
    }

    #[test]
    fn latin_breaks_at_spaces() {
        assert_eq!(
            fake_layout("hello world foo", 95.0),
            vec!["hello", "world foo"]
        );
        // 放不下一个词时才硬切。
        assert_eq!(fake_layout("hello world", 50.0), vec!["hello", "world"]);
        // 没有空格的长词硬切。
        assert_eq!(
            fake_layout("abcdefghij", 30.0),
            vec!["abc", "def", "ghi", "j"]
        );
        // 连着几个空格时断在最后一个后面，行尾一个都不留。
        assert_eq!(fake_layout("ab   cd", 20.0), vec!["ab", "cd"]);
    }

    #[test]
    fn explicit_newlines_and_empty() {
        assert_eq!(fake_layout("a\n\nb", 100.0), vec!["a", "", "b"]);
        // 只有空格的段落与空段落一样算空行；`\r\n` 不留痕。
        assert_eq!(fake_layout("a\n   \nb", 100.0), vec!["a", "", "b"]);
        assert_eq!(fake_layout("a\r\nb", 100.0), vec!["a", "b"]);
    }
}
