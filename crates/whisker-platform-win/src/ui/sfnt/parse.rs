//! SFNT/TTC 二进制目录偏移与 `name`/`OS/2` 表解析实现。

use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
};

use super::FaceMeta;

const MAX_NAME_TABLE_BYTES: usize = 1024 * 1024;
const MAX_TTC_FACES: usize = 64;

fn read_be_u16(buf: &[u8], off: usize) -> Option<u16> {
    let b = buf.get(off..off + 2)?;
    Some(u16::from_be_bytes([b[0], b[1]]))
}

fn read_be_u32(buf: &[u8], off: usize) -> Option<u32> {
    let b = buf.get(off..off + 4)?;
    Some(u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
}

pub(super) fn sfnt_offsets(file: &mut File) -> Option<Vec<u64>> {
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

pub(super) fn inspect_face_meta(file: &mut File, base: u64) -> Option<FaceMeta> {
    let mut hdr = [0u8; 12];
    file.seek(SeekFrom::Start(base)).ok()?;
    file.read_exact(&mut hdr).ok()?;
    let num_tables = (read_be_u16(&hdr, 4)? as usize).min(128);
    let mut dir = vec![0u8; num_tables * 16];
    file.read_exact(&mut dir).ok()?;
    let mut name_rec = None;
    let mut os2_rec = None;
    for i in 0..num_tables {
        let rec = i * 16;
        let tag = &dir[rec..rec + 4];
        let off = u64::from(read_be_u32(&dir, rec + 8)?);
        let len = read_be_u32(&dir, rec + 12)? as usize;
        if tag == b"name" {
            name_rec = Some((off, len.min(MAX_NAME_TABLE_BYTES)));
        } else if tag == b"OS/2" {
            os2_rec = Some((off, len));
        }
    }

    let weight = os2_rec.and_then(|(off, len)| {
        if len < 6 {
            return None;
        }
        let mut buf = [0u8; 2];
        file.seek(SeekFrom::Start(off.checked_add(4)?)).ok()?;
        file.read_exact(&mut buf).ok()?;
        let w = u16::from_be_bytes(buf);
        (100..=900).contains(&w).then_some(w)
    });

    let (off, name_len) = name_rec?;
    if name_len < 6 {
        return None;
    }
    let mut tbl = vec![0u8; name_len];
    file.seek(SeekFrom::Start(off)).ok()?;
    file.read_exact(&mut tbl).ok()?;
    let count = read_be_u16(&tbl, 2)? as usize;
    let str_off = read_be_u16(&tbl, 4)? as usize;
    let mut best1: Option<(u8, String)> = None;
    let mut best2: Option<(u8, String)> = None;
    let mut best16: Option<(u8, String)> = None;
    let mut best17: Option<(u8, String)> = None;
    let mut raw_names: Vec<(u8, String)> = Vec::new();
    for i in 0..count {
        let r = 6 + i * 12;
        if r + 12 > tbl.len() {
            break;
        }
        let pid = read_be_u16(&tbl, r)?;
        let eid = read_be_u16(&tbl, r + 2)?;
        let lid = read_be_u16(&tbl, r + 4)?;
        let nid = read_be_u16(&tbl, r + 6)?;
        if !matches!(nid, 1 | 2 | 16 | 17) {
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
        if nid == 1 || nid == 16 {
            raw_names.push((prio, trimmed.clone()));
        }
        let slot = match nid {
            1 => &mut best1,
            2 => &mut best2,
            16 => &mut best16,
            _ => &mut best17,
        };
        if slot.as_ref().is_none_or(|(bp, _)| prio > *bp) {
            *slot = Some((prio, trimmed));
        }
    }
    raw_names.sort_by(|a, b| b.0.cmp(&a.0));
    let mut all_names = Vec::new();
    for (_, n) in raw_names {
        if !all_names
            .iter()
            .any(|e: &String| e.eq_ignore_ascii_case(&n))
        {
            all_names.push(n);
        }
    }
    Some(FaceMeta {
        family1: best1.map(|(_, s)| s),
        sub2: best2.map(|(_, s)| s),
        family16: best16.map(|(_, s)| s),
        sub17: best17.map(|(_, s)| s),
        all_names,
        weight,
    })
}
