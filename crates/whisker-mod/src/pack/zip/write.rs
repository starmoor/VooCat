//! 标准单卷 zip 容器的归档写入、deflate 压缩回退与目录尾记录编码。

use std::io::Write;

use super::super::{PackError, Result};
use super::{
    CENTRAL_SIG, EOCD_SIG, FLAG_UTF8, LOCAL_SIG, METHOD_DEFLATE, METHOD_STORE, crc32, put16, put32,
};

fn zip_u32(n: usize) -> Result<u32> {
    u32::try_from(n)
        .ok()
        .filter(|&v| v < u32::MAX)
        .ok_or_else(|| PackError::Unsafe("压缩包超过标准 zip 上限，不支持 zip64".into()))
}

pub(in crate::pack) fn write_archive(entries: &[(String, Vec<u8>)]) -> Result<Vec<u8>> {
    let entry_count = u16::try_from(entries.len())
        .ok()
        .filter(|&n| n < u16::MAX)
        .ok_or_else(|| PackError::Unsafe("压缩包文件数超过标准 zip 上限，不支持 zip64".into()))?;
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, content) in entries {
        let name = name.as_bytes();
        let name_len = u16::try_from(name.len())
            .map_err(|_| PackError::Unsafe("压缩包里的路径名超过标准 zip 上限".into()))?;
        let crc = crc32(content);
        // 小脚本压不小多少，压完反而更大或压缩出错都原样存，避免空 Vec 被误当成更小的压缩结果。
        let mut encoder =
            flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::fast());
        let deflated = encoder
            .write_all(content)
            .and_then(|()| encoder.finish())
            .ok();
        let (method, stored): (u16, &[u8]) = match deflated.as_deref() {
            Some(deflate) if deflate.len() < content.len() => (METHOD_DEFLATE, deflate),
            _ => (METHOD_STORE, content),
        };
        let offset = zip_u32(out.len())?;
        let stored_len = zip_u32(stored.len())?;
        let plain_len = zip_u32(content.len())?;
        put32(&mut out, LOCAL_SIG);
        put16(&mut out, 20);
        put16(&mut out, FLAG_UTF8);
        put16(&mut out, method);
        // 时间与日期：1980-01-01 00:00，日期字段里日是 1，所以是 0x21。
        put16(&mut out, 0);
        put16(&mut out, 0x21);
        put32(&mut out, crc);
        put32(&mut out, stored_len);
        put32(&mut out, plain_len);
        put16(&mut out, name_len);
        put16(&mut out, 0);
        out.extend_from_slice(name);
        out.extend_from_slice(stored);

        put32(&mut central, CENTRAL_SIG);
        put16(&mut central, 20);
        put16(&mut central, 20);
        put16(&mut central, FLAG_UTF8);
        put16(&mut central, method);
        put16(&mut central, 0);
        put16(&mut central, 0x21);
        put32(&mut central, crc);
        put32(&mut central, stored_len);
        put32(&mut central, plain_len);
        put16(&mut central, name_len);
        put16(&mut central, 0);
        put16(&mut central, 0);
        put16(&mut central, 0);
        put16(&mut central, 0);
        put32(&mut central, 0);
        put32(&mut central, offset);
        central.extend_from_slice(name);
    }
    let central_offset = zip_u32(out.len())?;
    let central_len = zip_u32(central.len())?;
    out.extend_from_slice(&central);
    put32(&mut out, EOCD_SIG);
    put16(&mut out, 0);
    put16(&mut out, 0);
    put16(&mut out, entry_count);
    put16(&mut out, entry_count);
    put32(&mut out, central_len);
    put32(&mut out, central_offset);
    put16(&mut out, 0);
    Ok(out)
}
