//! 序列帧形象包 PNG 文件头预检与像素尺寸、内存边界校验。

use super::{MAX_STRIP_BYTES, MAX_STRIP_DIM, SpriteError};

/// 标准 8 字节 PNG 文件头魔数。
const PNG_MAGIC: [u8; 8] = [137, 80, 78, 71, 13, 10, 26, 10];
/// 读取 PNG 魔数与 IHDR 宽高所需的最小前缀字节数（8 魔数 + 4 长度 + 4 类型 + 8 宽高）。
const PNG_IHDR_MIN_BYTES: usize = 24;

/// 预检 PNG 魔数与首块 `IHDR` 宽高，并在解码前通过 `checked_rgba_bytes` 拦截解压内存炸弹。
pub(super) fn parse_png_ihdr_dims(png_bytes: &[u8]) -> Result<(u32, u32), SpriteError> {
    if png_bytes.is_empty() {
        return Err(SpriteError::new("PNG 数据为空"));
    }
    let magic_len = png_bytes.len().min(PNG_MAGIC.len());
    if png_bytes[..magic_len] != PNG_MAGIC[..magic_len] {
        return Err(SpriteError::new("不是合法 PNG（文件头魔数不匹配）"));
    }
    if png_bytes.len() < PNG_IHDR_MIN_BYTES {
        return Err(SpriteError::new("PNG 头不完整（不足 24 字节）"));
    }
    let chunk_len = u32::from_be_bytes([png_bytes[8], png_bytes[9], png_bytes[10], png_bytes[11]]);
    if chunk_len != 13 || &png_bytes[12..16] != b"IHDR" {
        return Err(SpriteError::new("PNG 首块不是合法 IHDR 块"));
    }
    let width = u32::from_be_bytes([png_bytes[16], png_bytes[17], png_bytes[18], png_bytes[19]]);
    let height = u32::from_be_bytes([png_bytes[20], png_bytes[21], png_bytes[22], png_bytes[23]]);
    checked_rgba_bytes(width, height)?;
    Ok((width, height))
}

/// 校验宽高与 4 MiB 解码缓冲上限，返回所需的 RGBA 字节总数。
pub(super) fn checked_rgba_bytes(width: u32, height: u32) -> Result<usize, SpriteError> {
    if width == 0 || height == 0 {
        return Err(SpriteError::new("序列帧宽高不能为 0"));
    }
    if width > MAX_STRIP_DIM || height > MAX_STRIP_DIM {
        return Err(SpriteError::new(format!(
            "序列帧尺寸 {width}×{height} 超过上限 {MAX_STRIP_DIM}"
        )));
    }
    let bytes = (width as usize)
        .checked_mul(height as usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| SpriteError::new("序列帧像素字节数溢出"))?;
    if bytes > MAX_STRIP_BYTES {
        return Err(SpriteError::new(format!(
            "序列帧解码内存 {bytes} 字节超过上限 {MAX_STRIP_BYTES}"
        )));
    }
    Ok(bytes)
}
