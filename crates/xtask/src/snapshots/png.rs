//! 纯标准库 8 位 PNG 解码器（支持 RFC 1951 DEFLATE 解压与多种色彩类型还原）。
//! 子模块导航：编码、滤波还原与 CRC32 校验 `codec`，DEFLATE/zlib 解压与 Adler32 校验 `deflate`。

mod codec;
mod deflate;

pub(super) use codec::encode_png;
use codec::{crc32, unfilter_row};
use deflate::inflate_zlib;

const PNG_SIG: [u8; 8] = [137, 80, 78, 71, 13, 10, 26, 10];

/// 非预乘 8 位 RGBA 图像。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct RgbaImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl RgbaImage {
    pub fn empty(width: u32, height: u32) -> Self {
        let len = (width as usize)
            .checked_mul(height as usize)
            .and_then(|n| n.checked_mul(4))
            .expect("图像尺寸溢出");
        Self {
            width,
            height,
            rgba: vec![0; len],
        }
    }
}

/// 解码非隔行 8 位 PNG（灰度 / RGB / 灰+透明 / RGBA）为 `RgbaImage`。
pub(super) fn decode_png(data: &[u8]) -> Result<RgbaImage, String> {
    if data.len() < 8 || data[..8] != PNG_SIG {
        return Err("不是有效的 PNG 文件头".into());
    }
    let mut pos = 8usize;
    let mut header: Option<(u32, u32, u8)> = None;
    let mut idat = Vec::new();
    let mut saw_iend = false;

    while pos + 12 <= data.len() {
        let len =
            u32::from_be_bytes([data[pos], data[pos + 1], data[pos + 2], data[pos + 3]]) as usize;
        let kind = &data[pos + 4..pos + 8];
        let body_start = pos + 8;
        let body_end = body_start
            .checked_add(len)
            .ok_or_else(|| "PNG chunk 长度溢出".to_string())?;
        if body_end + 4 > data.len() {
            return Err("PNG 数据截断".into());
        }
        let body = &data[body_start..body_end];
        let expected_crc = u32::from_be_bytes([
            data[body_end],
            data[body_end + 1],
            data[body_end + 2],
            data[body_end + 3],
        ]);
        if crc32(&data[pos + 4..body_end]) != expected_crc {
            return Err("PNG chunk CRC 校验失败".into());
        }
        match kind {
            b"IHDR" => {
                if body.len() != 13 {
                    return Err("IHDR 长度非法".into());
                }
                let w = u32::from_be_bytes([body[0], body[1], body[2], body[3]]);
                let h = u32::from_be_bytes([body[4], body[5], body[6], body[7]]);
                let bit_depth = body[8];
                let color_type = body[9];
                let compression = body[10];
                let filter = body[11];
                let interlace = body[12];
                if w == 0 || h == 0 {
                    return Err("PNG 尺寸为 0".into());
                }
                if bit_depth != 8 || compression != 0 || filter != 0 || interlace != 0 {
                    return Err(format!(
                        "不支持的 PNG 格式（depth={bit_depth}, comp={compression}, filter={filter}, interlace={interlace}）"
                    ));
                }
                if !matches!(color_type, 0 | 2 | 4 | 6) {
                    return Err(format!("不支持的 PNG 色彩类型：{color_type}"));
                }
                header = Some((w, h, color_type));
            }
            b"IDAT" => idat.extend_from_slice(body),
            b"IEND" => {
                saw_iend = true;
                break;
            }
            _ => {}
        }
        pos = body_end + 4;
    }

    let (width, height, color_type) = header.ok_or_else(|| "PNG 缺少 IHDR".to_string())?;
    if !saw_iend {
        return Err("PNG 缺少 IEND".into());
    }
    let bpp = match color_type {
        0 => 1usize,
        2 => 3,
        4 => 2,
        6 => 4,
        _ => unreachable!(),
    };
    let raw = inflate_zlib(&idat)?;
    let row_bytes = (width as usize)
        .checked_mul(bpp)
        .ok_or_else(|| "PNG 行宽溢出".to_string())?;
    let expected = (row_bytes + 1)
        .checked_mul(height as usize)
        .ok_or_else(|| "PNG 像素缓冲溢出".to_string())?;
    if raw.len() != expected {
        return Err(format!(
            "PNG 解压字节数不匹配：期望 {expected}，实际 {}",
            raw.len()
        ));
    }

    let mut prev = vec![0u8; row_bytes];
    let mut curr = vec![0u8; row_bytes];
    let mut rgba = Vec::with_capacity((width as usize) * (height as usize) * 4);
    for y in 0..height as usize {
        let base = y * (row_bytes + 1);
        let filter = raw[base];
        let src = &raw[base + 1..base + 1 + row_bytes];
        unfilter_row(filter, src, &prev, &mut curr, bpp)?;
        match color_type {
            0 => {
                for &g in &curr {
                    rgba.extend_from_slice(&[g, g, g, 255]);
                }
            }
            2 => {
                for px in curr.chunks_exact(3) {
                    rgba.extend_from_slice(&[px[0], px[1], px[2], 255]);
                }
            }
            4 => {
                for px in curr.chunks_exact(2) {
                    rgba.extend_from_slice(&[px[0], px[0], px[0], px[1]]);
                }
            }
            6 => rgba.extend_from_slice(&curr),
            _ => unreachable!(),
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    Ok(RgbaImage {
        width,
        height,
        rgba,
    })
}
