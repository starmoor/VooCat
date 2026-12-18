//! 标准单卷 zip 容器的字节读写、CRC32 校验与条目解压。

use std::io::{Read, Write};

use super::*;

pub(super) const LOCAL_SIG: u32 = 0x0403_4b50;
pub(super) const CENTRAL_SIG: u32 = 0x0201_4b50;
pub(super) const EOCD_SIG: u32 = 0x0605_4b50;
pub(super) const LOCAL_HEADER: usize = 30;
pub(super) const CENTRAL_HEADER: usize = 46;
pub(super) const EOCD_LEN: usize = 22;
/// zip 注释最多这么长，找目录尾记录时要跨过它。
const MAX_COMMENT: usize = 65_535;
/// 文件名是 UTF-8。
pub(super) const FLAG_UTF8: u16 = 0x0800;
pub(super) const FLAG_ENCRYPTED: u16 = 0x0001;
pub(super) const METHOD_STORE: u16 = 0;
pub(super) const METHOD_DEFLATE: u16 = 8;
/// APPNOTE Info-ZIP Unicode Path Extra Field 的头部标识（小端）。
const EXTRA_UNICODE_PATH: u16 = 0x7075;
/// Info-ZIP Unicode Path Extra Field 规范版本号。
const UNICODE_PATH_VERSION: u8 = 1;

fn zip_u32(n: usize) -> Result<u32> {
    u32::try_from(n)
        .ok()
        .filter(|&v| v < u32::MAX)
        .ok_or_else(|| PackError::Unsafe("压缩包超过标准 zip 上限，不支持 zip64".into()))
}

pub(super) fn write_archive(entries: &[(String, Vec<u8>)]) -> Result<Vec<u8>> {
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

pub(super) fn crc32(data: &[u8]) -> u32 {
    let mut crc = flate2::Crc::new();
    crc.update(data);
    crc.sum()
}

pub(super) fn put16(out: &mut Vec<u8>, value: u16) {
    out.extend_from_slice(&value.to_le_bytes());
}

pub(super) fn put32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn get16(bytes: &[u8], at: usize) -> Option<u16> {
    let raw = bytes.get(at..at + 2)?;
    Some(u16::from_le_bytes([raw[0], raw[1]]))
}

fn get32(bytes: &[u8], at: usize) -> Option<u32> {
    let raw = bytes.get(at..at + 4)?;
    Some(u32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]))
}

/// 目录里的一条记录。
pub(super) struct Entry {
    pub(super) name: String,
    method: u16,
    crc: u32,
    /// 压缩后的大小。
    packed: u32,
    /// 解开后的大小。
    plain: u32,
    /// 这一条的数据在压缩包里的起点。
    data_at: usize,
}

/// 读 zip 的目录。只认单卷、不加密、不用 zip64 的包，存储与 deflate 两种压缩方法。
pub(super) fn read_entries(bytes: &[u8], limits: PackLimits) -> Result<Vec<Entry>> {
    if bytes.len() < EOCD_LEN {
        return Err(PackError::Archive("文件太短，不是 zip".into()));
    }
    // 目录尾记录在文件末尾，后面最多跟一段注释。从后往前找，注释长度对得上剩余字节数的才算，
    // 免得注释里恰好夹着一段同样的签名。
    let scan_from = bytes.len().saturating_sub(EOCD_LEN + MAX_COMMENT);
    let mut eocd = None;
    for at in (scan_from..=bytes.len() - EOCD_LEN).rev() {
        if get32(bytes, at) == Some(EOCD_SIG)
            && get16(bytes, at + 20)
                .is_some_and(|comment| at + EOCD_LEN + comment as usize == bytes.len())
        {
            eocd = Some(at);
            break;
        }
    }
    let eocd =
        eocd.ok_or_else(|| PackError::Archive("找不到 zip 的目录，不是 zip 或者已经坏了".into()))?;
    let (disk, cd_disk, entries_here, entries_total, cd_size, cd_offset) = (
        get16(bytes, eocd + 4),
        get16(bytes, eocd + 6),
        get16(bytes, eocd + 8),
        get16(bytes, eocd + 10),
        get32(bytes, eocd + 12),
        get32(bytes, eocd + 16),
    );
    let simple = |what: &str| PackError::Archive(format!("只认最普通的 zip，这个{what}"));
    if disk != Some(0) || cd_disk != Some(0) || entries_here != entries_total {
        return Err(simple("分了卷"));
    }
    if entries_total == Some(u16::MAX) || cd_size == Some(u32::MAX) || cd_offset == Some(u32::MAX) {
        return Err(simple("用了 zip64"));
    }
    let (Some(entries), Some(cd_size), Some(cd_offset)) = (entries_total, cd_size, cd_offset)
    else {
        return Err(simple("目录读不出来"));
    };
    if entries as usize > limits.max_files {
        return Err(PackError::Unsafe(format!(
            "压缩包里有 {entries} 个文件，最多 {} 个",
            limits.max_files
        )));
    }
    // 目录必须在目录尾记录前面，且整个落在文件里。偏移是包里写的数，不查就会拿它去切别的地方。
    let cd_end = cd_offset
        .checked_add(cd_size)
        .filter(|end| *end as usize <= eocd)
        .ok_or_else(|| PackError::Archive("目录的位置对不上".into()))?;
    let central = &bytes[cd_offset as usize..cd_end as usize];
    let mut out = Vec::new();
    let mut at = 0usize;
    for _ in 0..entries {
        if at
            .checked_add(CENTRAL_HEADER)
            .is_none_or(|end| end > central.len())
            || get32(central, at) != Some(CENTRAL_SIG)
        {
            return Err(PackError::Archive("目录里的条目读不出来".into()));
        }
        let (flags, method, crc, packed, plain, name_len, extra_len, comment_len, external, local) = (
            get16(central, at + 8),
            get16(central, at + 10),
            get32(central, at + 16),
            get32(central, at + 20),
            get32(central, at + 24),
            get16(central, at + 28),
            get16(central, at + 30),
            get16(central, at + 32),
            get32(central, at + 38),
            get32(central, at + 42),
        );
        let (
            Some(flags),
            Some(method),
            Some(crc),
            Some(packed),
            Some(plain),
            Some(name_len),
            Some(extra_len),
            Some(comment_len),
            Some(external),
            Some(local),
        ) = (
            flags,
            method,
            crc,
            packed,
            plain,
            name_len,
            extra_len,
            comment_len,
            external,
            local,
        )
        else {
            return Err(PackError::Archive("目录里的条目读不出来".into()));
        };
        let bad_entry = || PackError::Archive("目录里的条目读不出来".into());
        let name_at = at + CENTRAL_HEADER;
        let name_end = name_at
            .checked_add(name_len as usize)
            .ok_or_else(bad_entry)?;
        let extra_end = name_end
            .checked_add(extra_len as usize)
            .ok_or_else(bad_entry)?;
        let next = extra_end
            .checked_add(comment_len as usize)
            .filter(|&n| n <= central.len())
            .ok_or_else(bad_entry)?;
        let name = decode_entry_name(&central[name_at..name_end], &central[name_end..extra_end])?;
        if flags & FLAG_ENCRYPTED != 0 {
            return Err(simple("是加密的"));
        }
        // 外部属性的高 16 位在 Unix 上是文件模式，0o120000 是符号链接。
        if external >> 16 & 0o170000 == 0o120000 {
            return Err(PackError::Unsafe(format!("符号链接：{name}")));
        }
        if !matches!(method, METHOD_STORE | METHOD_DEFLATE) {
            return Err(PackError::Archive(format!(
                "{name} 用的压缩方法不支持，只认存储与 deflate"
            )));
        }
        if plain as u64 > limits.max_file_bytes {
            return Err(PackError::Unsafe(format!(
                "{name} 解开有 {plain} 字节，单个文件最多 {}",
                limits.max_file_bytes
            )));
        }
        // 数据的起点按本地文件头算，它带的额外字段长度可以与目录里的不一样。
        let bad_header = || PackError::Archive(format!("{name} 的文件头对不上"));
        let local = local as usize;
        let header_end = local
            .checked_add(LOCAL_HEADER)
            .filter(|&end| end <= cd_offset as usize)
            .ok_or_else(bad_header)?;
        if get32(bytes, local) != Some(LOCAL_SIG) {
            return Err(bad_header());
        }
        let (Some(local_name), Some(local_extra)) =
            (get16(bytes, local + 26), get16(bytes, local + 28))
        else {
            return Err(bad_header());
        };
        let data_at = header_end
            .checked_add(local_name as usize)
            .and_then(|n| n.checked_add(local_extra as usize))
            .ok_or_else(bad_header)?;
        // 数据必须整个落在目录前面。偏移与大小都是包里写的数，不查就会拿它去切别的地方。
        data_at
            .checked_add(packed as usize)
            .filter(|end| *end <= cd_offset as usize)
            .ok_or_else(|| PackError::Archive(format!("{name} 的数据跑到目录里去了")))?;
        at = next;
        out.push(Entry {
            name,
            method,
            crc,
            packed,
            plain,
            data_at,
        });
    }
    Ok(out)
}

/// 解码中央目录文件名：优先按 UTF-8 解析；失败时回退解析 Info-ZIP `0x7075` Unicode 路径扩展字段。
/// 解码结果仍会交回 `pack::unpack` 执行 `separators` 与 `check_name` 路径安全门禁。
fn decode_entry_name(raw_name: &[u8], extra: &[u8]) -> Result<String> {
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

/// 解开一个条目的数据并核对校验和。
pub(super) fn unpack_entry(bytes: &[u8], entry: &Entry, limits: PackLimits) -> Result<Vec<u8>> {
    let data = &bytes[entry.data_at..entry.data_at + entry.packed as usize];
    let content = match entry.method {
        METHOD_STORE => {
            if entry.packed != entry.plain {
                return Err(PackError::Archive(format!("{} 的大小对不上", entry.name)));
            }
            data.to_vec()
        }
        _ => {
            let mut out = Vec::new();
            // 多读一个字节就停：声明的大小不可信，解压不能没有上限。
            let cap = limits.max_file_bytes.saturating_add(1);
            flate2::read::DeflateDecoder::new(data)
                .take(cap)
                .read_to_end(&mut out)
                .map_err(|e| PackError::Archive(format!("{} 解不开：{e}", entry.name)))?;
            if out.len() as u64 > limits.max_file_bytes {
                return Err(PackError::Unsafe(format!(
                    "{} 解开超过 {} 字节",
                    entry.name, limits.max_file_bytes
                )));
            }
            out
        }
    };
    if content.len() as u64 != entry.plain as u64 {
        return Err(PackError::Archive(format!(
            "{} 的大小与目录里写的不一样",
            entry.name
        )));
    }
    if crc32(&content) != entry.crc {
        return Err(PackError::Archive(format!(
            "{} 的校验和不对，包坏了",
            entry.name
        )));
    }
    Ok(content)
}
