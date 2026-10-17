//! 纯 Rust 轻量 SFNT/TTC 字体 `name` 表解析器，用于读取 `%VOOCAT_HOME%\fonts\` 族名与 TTC 字面索引。

use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::Path,
};

const MAX_NAME_TABLE_BYTES: usize = 1024 * 1024;
const MAX_TTC_FACES: usize = 32;

/// 读取 SFNT/TTC 指定字面的 `name` 表，返回 `(nameID=1, nameID=16)`。
pub(crate) fn inspect_names(
    path: &Path,
    face_index: usize,
) -> Option<(Option<String>, Option<String>)> {
    let mut file = File::open(path).ok()?;
    let offsets = sfnt_offsets(&mut file)?;
    let base = *offsets.get(face_index)?;
    inspect_face_names(&mut file, base)
}

/// 在 `.ttc` 集合中查找匹配目标族名的字面索引（非 TTC 或未命中时返回 `0`）。
pub(crate) fn find_ttc_index(path: &Path, target_family: &str) -> u32 {
    if !path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("ttc"))
    {
        return 0;
    }
    let Ok(mut file) = File::open(path) else {
        return 0;
    };
    let Some(offsets) = sfnt_offsets(&mut file) else {
        return 0;
    };
    let mut fallback_16 = None;
    for (idx, &base) in offsets.iter().enumerate() {
        let Some((f1, f16)) = inspect_face_names(&mut file, base) else {
            continue;
        };
        if f1
            .as_deref()
            .is_some_and(|s| s.eq_ignore_ascii_case(target_family))
        {
            return idx as u32;
        }
        if fallback_16.is_none()
            && f16
                .as_deref()
                .is_some_and(|s| s.eq_ignore_ascii_case(target_family))
        {
            fallback_16 = Some(idx as u32);
        }
    }
    fallback_16.unwrap_or(0)
}

fn read_be_u16(buf: &[u8], off: usize) -> Option<u16> {
    let b = buf.get(off..off + 2)?;
    Some(u16::from_be_bytes([b[0], b[1]]))
}

fn read_be_u32(buf: &[u8], off: usize) -> Option<u32> {
    let b = buf.get(off..off + 4)?;
    Some(u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
}

fn sfnt_offsets(file: &mut File) -> Option<Vec<u64>> {
    let mut hdr = [0u8; 12];
    file.seek(SeekFrom::Start(0)).ok()?;
    file.read_exact(&mut hdr).ok()?;
    match &hdr[0..4] {
        b"ttcf" => {
            let count = (read_be_u32(&hdr, 8)? as usize).min(MAX_TTC_FACES);
            let mut raw = vec![0u8; count * 4];
            file.read_exact(&mut raw).ok()?;
            (0..count)
                .map(|i| read_be_u32(&raw, i * 4).map(u64::from))
                .collect()
        }
        [0, 1, 0, 0] | b"OTTO" | b"true" => Some(vec![0]),
        _ => None,
    }
}

fn inspect_face_names(file: &mut File, base: u64) -> Option<(Option<String>, Option<String>)> {
    let mut hdr = [0u8; 12];
    file.seek(SeekFrom::Start(base)).ok()?;
    file.read_exact(&mut hdr).ok()?;
    let num_tables = (read_be_u16(&hdr, 4)? as usize).min(128);
    let mut dir = vec![0u8; num_tables * 16];
    file.read_exact(&mut dir).ok()?;
    let mut name_off = None;
    let mut name_len = 0usize;
    for i in 0..num_tables {
        let rec = i * 16;
        if &dir[rec..rec + 4] == b"name" {
            name_off = Some(u64::from(read_be_u32(&dir, rec + 8)?));
            name_len = (read_be_u32(&dir, rec + 12)? as usize).min(MAX_NAME_TABLE_BYTES);
            break;
        }
    }
    let off = name_off?;
    if name_len < 6 {
        return None;
    }
    let mut tbl = vec![0u8; name_len];
    file.seek(SeekFrom::Start(off)).ok()?;
    file.read_exact(&mut tbl).ok()?;
    let count = read_be_u16(&tbl, 2)? as usize;
    let str_off = read_be_u16(&tbl, 4)? as usize;
    let mut best1: Option<(u8, String)> = None;
    let mut best16: Option<(u8, String)> = None;
    for i in 0..count {
        let r = 6 + i * 12;
        if r + 12 > tbl.len() {
            break;
        }
        let pid = read_be_u16(&tbl, r)?;
        let eid = read_be_u16(&tbl, r + 2)?;
        let lid = read_be_u16(&tbl, r + 4)?;
        let nid = read_be_u16(&tbl, r + 6)?;
        if nid != 1 && nid != 16 {
            continue;
        }
        let len = read_be_u16(&tbl, r + 8)? as usize;
        let soff = str_off.checked_add(read_be_u16(&tbl, r + 10)? as usize)?;
        let Some(bytes) = tbl.get(soff..soff.checked_add(len)?) else {
            continue;
        };
        let (prio, text) = match (pid, eid) {
            (3, 1 | 10) | (0, _) => {
                let units: Vec<u16> = bytes
                    .chunks_exact(2)
                    .map(|c| u16::from_be_bytes([c[0], c[1]]))
                    .collect();
                let s = String::from_utf16_lossy(&units);
                let p = if pid == 3 && lid == 0x0409 {
                    100
                } else if pid == 3 && lid == 0x0804 {
                    90
                } else if pid == 3 {
                    70
                } else {
                    50
                };
                (p, s)
            }
            (1, 0) if bytes.is_ascii() => (
                if lid == 0 { 25 } else { 15 },
                String::from_utf8_lossy(bytes).into_owned(),
            ),
            _ => continue,
        };
        let trimmed = text.trim_matches(['\0', ' ']).to_string();
        if trimmed.is_empty() {
            continue;
        }
        let slot = if nid == 1 { &mut best1 } else { &mut best16 };
        if slot.as_ref().is_none_or(|(bp, _)| prio > *bp) {
            *slot = Some((prio, trimmed));
        }
    }
    Some((best1.map(|(_, s)| s), best16.map(|(_, s)| s)))
}
