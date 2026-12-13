//! 文字：用系统字体把一段话排成行再栅格化。逐字符排版，中文够用，不做连写与复杂断词。
//! 栅格化按画布的像素缩放来做，所以放大后边缘依然清晰。

use std::io::{self, ErrorKind, Read};

use ab_glyph::{Font as _, FontRef, PxScale, ScaleFont};
use memmap2::{Mmap, MmapOptions};
mod draw;
pub use draw::{draw, draw_t, draw_weighted};

#[cfg(test)]
use crate::canvas::Canvas;
#[cfg(test)]
use draw::for_each_glyph;
#[cfg(test)]
use tiny_skia::{Color, Transform};

/// 单次排版的逻辑字号上限，避免极大有限值触发超大栅格缓冲分配。
const MAX_FONT_SIZE: f32 = 512.0;
/// 单字形栅格化尺寸与像素上限（4M 像素，约 16 MiB `f32` 覆盖率缓冲）。
const MAX_GLYPH_DIM: u32 = 2048;
const MAX_GLYPH_PIXELS: usize = 4_194_304;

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
    let size = size.min(MAX_FONT_SIZE);
    let max_width = if max_width.is_finite() {
        max_width.max(0.0)
    } else if max_width.is_infinite() && max_width.is_sign_negative() {
        0.0
    } else {
        f32::INFINITY
    };
    let face = font.font();
    let scaled = face.as_scaled(PxScale { x: size, y: size });
    let line_height = (scaled.ascent() - scaled.descent()) * 1.3;
    let advance = |ch: char| {
        let w = scaled.h_advance(scaled.font.glyph_id(ch));
        if w.is_finite() && w > 0.0 { w } else { 0.0 }
    };
    let mut lines = Vec::new();
    for paragraph in text.split('\n') {
        wrap_paragraph(paragraph, max_width, advance, &mut lines);
    }
    let width = lines
        .iter()
        .map(|line| line.chars().map(advance).sum::<f32>())
        .fold(0.0, f32::max)
        .min(max_width);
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

#[cfg(test)]
mod tests;
