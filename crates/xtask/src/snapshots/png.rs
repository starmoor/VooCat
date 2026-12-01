//! 纯标准库 8 位 PNG 编解码器（支持 RFC 1951 DEFLATE 解压、PNG 滤波还原与无损存储块编码）。
//! 子模块导航：DEFLATE/zlib 解压与 Adler32 校验 `deflate`。

mod deflate;

use deflate::{adler32, inflate_zlib};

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

/// 将 `RgbaImage` 编码为无损 8 位 RGBA PNG（采用 zlib 存储块，零外部依赖）。
pub(super) fn encode_png(img: &RgbaImage) -> Result<Vec<u8>, String> {
    let expected = (img.width as usize)
        .checked_mul(img.height as usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| "PNG 编码尺寸溢出".to_string())?;
    if img.width == 0 || img.height == 0 || img.rgba.len() != expected {
        return Err("PNG 编码输入尺寸与 RGBA 长度不一致".into());
    }
    let row_bytes = (img.width as usize) * 4;
    let mut raw = Vec::with_capacity((row_bytes + 1) * img.height as usize);
    for row in img.rgba.chunks_exact(row_bytes) {
        raw.push(0); // Filter: None
        raw.extend_from_slice(row);
    }

    let mut zlib = Vec::with_capacity(raw.len() + (raw.len() / 65535 + 1) * 5 + 6);
    zlib.extend_from_slice(&[0x78, 0x01]);
    let mut offset = 0usize;
    while offset < raw.len() {
        let take = (raw.len() - offset).min(65535);
        let is_last = offset + take == raw.len();
        zlib.push(u8::from(is_last));
        let len = take as u16;
        zlib.extend_from_slice(&len.to_le_bytes());
        zlib.extend_from_slice(&(!len).to_le_bytes());
        zlib.extend_from_slice(&raw[offset..offset + take]);
        offset += take;
    }
    zlib.extend_from_slice(&adler32(&raw).to_be_bytes());

    let mut out = Vec::with_capacity(8 + 25 + zlib.len() + 24);
    out.extend_from_slice(&PNG_SIG);
    let mut ihdr = [0u8; 13];
    ihdr[0..4].copy_from_slice(&img.width.to_be_bytes());
    ihdr[4..8].copy_from_slice(&img.height.to_be_bytes());
    ihdr[8] = 8; // bit depth
    ihdr[9] = 6; // RGBA
    write_chunk(&mut out, b"IHDR", &ihdr);
    write_chunk(&mut out, b"IDAT", &zlib);
    write_chunk(&mut out, b"IEND", &[]);
    Ok(out)
}

fn write_chunk(out: &mut Vec<u8>, kind: &[u8; 4], body: &[u8]) {
    out.extend_from_slice(&(body.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend_from_slice(kind);
    out.extend_from_slice(body);
    let crc = crc32(&out[start..]);
    out.extend_from_slice(&crc.to_be_bytes());
}

fn unfilter_row(
    filter: u8,
    src: &[u8],
    prev: &[u8],
    dst: &mut [u8],
    bpp: usize,
) -> Result<(), String> {
    match filter {
        0 => dst.copy_from_slice(src),
        1 => {
            for i in 0..src.len() {
                let left = if i >= bpp { dst[i - bpp] } else { 0 };
                dst[i] = src[i].wrapping_add(left);
            }
        }
        2 => {
            for i in 0..src.len() {
                dst[i] = src[i].wrapping_add(prev[i]);
            }
        }
        3 => {
            for i in 0..src.len() {
                let left = if i >= bpp { dst[i - bpp] as u16 } else { 0 };
                let up = prev[i] as u16;
                dst[i] = src[i].wrapping_add(((left + up) / 2) as u8);
            }
        }
        4 => {
            for i in 0..src.len() {
                let a = if i >= bpp { dst[i - bpp] } else { 0 };
                let b = prev[i];
                let c = if i >= bpp { prev[i - bpp] } else { 0 };
                dst[i] = src[i].wrapping_add(paeth(a, b, c));
            }
        }
        other => return Err(format!("未知 PNG 滤波类型：{other}")),
    }
    Ok(())
}

fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let (a, b, c) = (a as i32, b as i32, c as i32);
    let p = a + b - c;
    let pa = (p - a).abs();
    let pb = (p - b).abs();
    let pc = (p - c).abs();
    if pa <= pb && pa <= pc {
        a as u8
    } else if pb <= pc {
        b as u8
    } else {
        c as u8
    }
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for &b in bytes {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = if (crc & 1) != 0 {
                (crc >> 1) ^ 0xedb8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}
