//! zip 中央目录条目的 UTF-8 文件名解析与 Info-ZIP `0x7075` Unicode 路径回退。

use super::super::{PackError, Result};
use super::{crc32, get16};

/// APPNOTE Info-ZIP Unicode Path Extra Field 的头部标识（小端）。
const EXTRA_UNICODE_PATH: u16 = 0x7075;
/// Info-ZIP Unicode Path Extra Field 规范版本号。
const UNICODE_PATH_VERSION: u8 = 1;

/// 解码中央目录文件名：优先按 UTF-8 解析；失败时回退解析 Info-ZIP `0x7075` Unicode 路径扩展字段。
/// 解码结果仍会交回 `pack::unpack` 执行 `separators` 与 `check_name` 路径安全门禁。
pub(super) fn decode_entry_name(raw_name: &[u8], extra: &[u8]) -> Result<String> {
    if let Ok(name) = std::str::from_utf8(raw_name) {
        return Ok(name.to_string());
    }
    if let Some(name) = parse_unicode_path(raw_name, extra) {
        return Ok(name);
    }
    Err(PackError::Archive(
        "压缩包里的文件名不是 UTF-8（且未找到有效的 0x7075 Unicode 路径扩展字段），请改用 UTF-8 文件名重新压缩或使用 `voocat mod export` 打包".into(),
    ))
}

fn parse_unicode_path(raw_name: &[u8], extra: &[u8]) -> Option<String> {
    let raw_crc = crc32(raw_name);
    let mut pos = 0usize;
    while let Some(header_end) = pos.checked_add(4) {
        if header_end > extra.len() {
            break;
        }
        let header_id = get16(extra, pos)?;
        let data_size = get16(extra, pos + 2)? as usize;
        let data_end = header_end.checked_add(data_size)?;
        if data_end > extra.len() {
            break;
        }
        if header_id == EXTRA_UNICODE_PATH {
            let data = &extra[header_end..data_end];
            if data.len() >= 5
                && data[0] == UNICODE_PATH_VERSION
                && u32::from_le_bytes([data[1], data[2], data[3], data[4]]) == raw_crc
            {
                return std::str::from_utf8(&data[5..]).ok().map(str::to_string);
            }
        }
        pos = data_end;
    }
    None
}
