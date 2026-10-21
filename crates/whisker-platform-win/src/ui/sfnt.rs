//! 纯 Rust 轻量 SFNT/TTC 字体 `name`/`OS/2` 表解析器，用于读取自定义字体族名并按简体中文与目标字重选择 TTC 字面索引。

use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::Path,
};

const MAX_NAME_TABLE_BYTES: usize = 1024 * 1024;
const MAX_TTC_FACES: usize = 64;

/// 单个字面的关键元数据（`nameID` 1/2/16/17、多语言候选族名与 `OS/2` `usWeightClass`）。
#[derive(Debug, Clone, Default)]
pub(crate) struct FaceMeta {
    pub(crate) family1: Option<String>,
    pub(crate) sub2: Option<String>,
    pub(crate) family16: Option<String>,
    pub(crate) sub17: Option<String>,
    pub(crate) all_names: Vec<String>,
    pub(crate) weight: Option<u16>,
}

/// 从字体文件（单文件或 TTC 集合）中选出的最佳字面结果。
#[derive(Debug, Clone)]
pub(crate) struct FacePick {
    pub(crate) index: u32,
    pub(crate) family1: Option<String>,
    pub(crate) family16: Option<String>,
    pub(crate) all_names: Vec<String>,
    pub(crate) exact_weight: bool,
}

pub(crate) fn is_ttc_path(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("ttc"))
}

/// 在 `.ttc` 集合中按目标族名与目标字重查找最佳字面索引（非 TTC 或未命中时返回 `0`）。
pub(crate) fn find_ttc_index_for_weight(
    path: &Path,
    target_family: &str,
    target_weight: u16,
) -> u32 {
    if !is_ttc_path(path) {
        return 0;
    }
    let Ok(mut file) = File::open(path) else {
        return 0;
    };
    let Some(offsets) = sfnt_offsets(&mut file) else {
        return 0;
    };
    let mut best: Option<(i32, u32)> = None;
    for (idx, &base) in offsets.iter().enumerate() {
        let Some(meta) = inspect_face_meta(&mut file, base) else {
            continue;
        };
        let match_1 = meta
            .family1
            .as_deref()
            .is_some_and(|s| s.eq_ignore_ascii_case(target_family));
        let match_16 = meta
            .family16
            .as_deref()
            .is_some_and(|s| s.eq_ignore_ascii_case(target_family));
        if !match_1 && !match_16 {
            continue;
        }
        let (w_score, _) = score_face_weight(&meta, target_weight);
        let score = w_score + if match_1 { 20 } else { 0 };
        if best.is_none_or(|(bs, _)| score > bs) {
            best = Some((score, idx as u32));
        }
    }
    best.map_or(0, |(_, idx)| idx)
}

/// 为自定义字体文件（尤其是多字面 `.ttc`，如 `PingFang.ttc`）按简体中文优先与目标字重挑出最佳字面。
pub(crate) fn select_best_face(path: &Path, target_weight: u16) -> Option<FacePick> {
    let mut file = File::open(path).ok()?;
    let offsets = sfnt_offsets(&mut file)?;
    let mut best: Option<(i32, FacePick)> = None;
    for (idx, &base) in offsets.iter().enumerate() {
        let Some(meta) = inspect_face_meta(&mut file, base) else {
            continue;
        };
        let (score, exact_weight) = score_custom_face(&meta, target_weight);
        let pick = FacePick {
            index: idx as u32,
            family1: meta.family1,
            family16: meta.family16,
            all_names: meta.all_names,
            exact_weight,
        };
        if best.as_ref().is_none_or(|(bs, _)| score > *bs) {
            best = Some((score, pick));
        }
    }
    best.map(|(_, p)| p)
}

fn score_custom_face(meta: &FaceMeta, target_weight: u16) -> (i32, bool) {
    let fam = meta
        .family16
        .as_deref()
        .or(meta.family1.as_deref())
        .unwrap_or("");
    let fam_low = fam.to_ascii_lowercase();
    let mut score = 0i32;

    if fam.starts_with('.') || fam.starts_with('@') || fam_low.contains("vertical") {
        score -= 500;
    }

    if is_sc_family(&fam_low, fam) {
        score += 200;
    } else if is_non_sc_cjk_family(&fam_low, fam) {
        score -= 150;
    }

    let (w_score, exact) = score_face_weight(meta, target_weight);
    (score + w_score, exact)
}

fn score_face_weight(meta: &FaceMeta, target_weight: u16) -> (i32, bool) {
    let sub = meta
        .sub17
        .as_deref()
        .or(meta.sub2.as_deref())
        .unwrap_or("")
        .to_ascii_lowercase();
    let fam = meta
        .family1
        .as_deref()
        .or(meta.family16.as_deref())
        .unwrap_or("")
        .to_ascii_lowercase();
    let penalized = ["italic", "oblique", "condensed", "narrow"]
        .iter()
        .any(|kw| sub.contains(kw) || fam.contains(kw));
    let face_weight = meta
        .weight
        .filter(|w| (100..=900).contains(w))
        .unwrap_or_else(|| infer_weight_from_labels(&sub, &fam));
    let diff = (i32::from(face_weight) - i32::from(target_weight)).abs();
    let mut score = 100 - diff / 5;
    if target_weight == 400 && face_weight == 400 {
        score += 5;
    }
    if penalized {
        score -= 120;
    }
    let exact = !penalized
        && if target_weight >= 500 {
            face_weight >= 500 && diff <= 100
        } else {
            diff <= 100
        };
    (score, exact)
}

fn is_sc_family(low: &str, raw: &str) -> bool {
    has_region_token(low, "sc")
        || has_region_token(low, "gb")
        || has_region_token(low, "cn")
        || low.contains("hans")
        || low.contains("gb18030")
        || raw.contains("简体")
        || raw.contains("簡體")
        || raw.ends_with("-简")
}

fn is_non_sc_cjk_family(low: &str, raw: &str) -> bool {
    ["tc", "hk", "mo", "tw", "jp", "kr"]
        .iter()
        .any(|tok| has_region_token(low, tok))
        || low.contains("hant")
        || raw.contains("繁体")
        || raw.contains("繁體")
        || raw.ends_with("-繁")
}

fn has_region_token(low: &str, tok: &str) -> bool {
    low.split(|c: char| !c.is_ascii_alphanumeric())
        .any(|part| part == tok)
}

fn infer_weight_from_labels(sub: &str, fam: &str) -> u16 {
    for text in [sub, fam] {
        if text.contains("extralight") || text.contains("ultralight") {
            return 200;
        }
        if text.contains("thin") || text.contains("hairline") {
            return 100;
        }
        if text.contains("light") || text.contains("w2") {
            return 300;
        }
        if text.contains("semibold")
            || text.contains("demibold")
            || text.contains("w6")
            || text.contains("semi")
            || text.contains("demi")
        {
            return 600;
        }
        if text.contains("extrabold")
            || text.contains("ultrabold")
            || text.contains("black")
            || text.contains("heavy")
            || text.contains("w8")
        {
            return 800;
        }
        if text.contains("bold") || text.contains("w7") {
            return 700;
        }
        if text.contains("medium") || text.contains("w5") {
            return 500;
        }
        if text.contains("regular") || text.contains("normal") || text.contains("w3") {
            return 400;
        }
    }
    400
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

fn inspect_face_meta(file: &mut File, base: u64) -> Option<FaceMeta> {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn build_name_table(entries: &[(u16, &str)]) -> Vec<u8> {
        let str_off = 6 + entries.len() * 12;
        let mut out = Vec::new();
        out.extend_from_slice(&0u16.to_be_bytes());
        out.extend_from_slice(&(entries.len() as u16).to_be_bytes());
        out.extend_from_slice(&(str_off as u16).to_be_bytes());
        let mut strings = Vec::new();
        for &(nid, text) in entries {
            let encoded: Vec<u8> = text.encode_utf16().flat_map(u16::to_be_bytes).collect();
            out.extend_from_slice(&3u16.to_be_bytes());
            out.extend_from_slice(&1u16.to_be_bytes());
            out.extend_from_slice(&0x0409u16.to_be_bytes());
            out.extend_from_slice(&nid.to_be_bytes());
            out.extend_from_slice(&(encoded.len() as u16).to_be_bytes());
            out.extend_from_slice(&(strings.len() as u16).to_be_bytes());
            strings.extend_from_slice(&encoded);
        }
        out.extend_from_slice(&strings);
        out
    }

    fn build_ttc(faces: &[(&str, &str, u16)]) -> Vec<u8> {
        let count = faces.len();
        let hdr_len = 12 + count * 4;
        let mut buf = vec![0u8; hdr_len];
        buf[0..4].copy_from_slice(b"ttcf");
        buf[4..8].copy_from_slice(&0x0001_0000u32.to_be_bytes());
        buf[8..12].copy_from_slice(&(count as u32).to_be_bytes());
        let mut offsets = Vec::with_capacity(count);
        for &(fam, sub, weight) in faces {
            let face_off = buf.len() as u32;
            offsets.push(face_off);
            let name_tbl = build_name_table(&[(1, fam), (2, sub), (16, fam), (17, sub)]);
            let mut os2_tbl = vec![0u8; 6];
            os2_tbl[4..6].copy_from_slice(&weight.to_be_bytes());
            let dir_end = buf.len() + 12 + 2 * 16;
            let name_off = dir_end as u32;
            let os2_off = (dir_end + name_tbl.len()) as u32;
            buf.extend_from_slice(&[0, 1, 0, 0]);
            buf.extend_from_slice(&2u16.to_be_bytes());
            buf.extend_from_slice(&[0; 6]);
            buf.extend_from_slice(b"OS/2");
            buf.extend_from_slice(&0u32.to_be_bytes());
            buf.extend_from_slice(&os2_off.to_be_bytes());
            buf.extend_from_slice(&(os2_tbl.len() as u32).to_be_bytes());
            buf.extend_from_slice(b"name");
            buf.extend_from_slice(&0u32.to_be_bytes());
            buf.extend_from_slice(&name_off.to_be_bytes());
            buf.extend_from_slice(&(name_tbl.len() as u32).to_be_bytes());
            buf.extend_from_slice(&name_tbl);
            buf.extend_from_slice(&os2_tbl);
        }
        for (i, off) in offsets.into_iter().enumerate() {
            let pos = 12 + i * 4;
            buf[pos..pos + 4].copy_from_slice(&off.to_be_bytes());
        }
        buf
    }

    #[test]
    fn select_best_face_prefers_sc_and_requested_weight_in_ttc() {
        let raw = build_ttc(&[
            ("PingFang HK", "Ultralight", 200),
            ("PingFang TC", "Regular", 400),
            (".PingFang SC", "Regular", 400),
            ("PingFang SC", "Light", 300),
            ("PingFang SC", "Regular", 400),
            ("PingFang SC", "Medium", 500),
            ("PingFang SC", "Semibold", 600),
        ]);
        let path = std::env::temp_dir().join("voocat_test_pingfang.ttc");
        std::fs::write(&path, &raw).unwrap();

        let p400 = select_best_face(&path, 400).unwrap();
        assert_eq!(p400.index, 4);
        assert_eq!(p400.family1.as_deref(), Some("PingFang SC"));
        assert!(p400.exact_weight);

        let p300 = select_best_face(&path, 300).unwrap();
        assert_eq!(p300.index, 3);
        assert!(p300.exact_weight);

        let p500 = select_best_face(&path, 500).unwrap();
        assert_eq!(p500.index, 5);
        assert!(p500.exact_weight);

        let p600 = select_best_face(&path, 600).unwrap();
        assert_eq!(p600.index, 6);
        assert!(p600.exact_weight);

        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn select_best_face_prefers_heiti_sc_over_tc() {
        let raw = build_ttc(&[("Heiti TC", "Medium", 500), ("Heiti SC", "Medium", 500)]);
        let path = std::env::temp_dir().join("voocat_test_heiti.ttc");
        std::fs::write(&path, &raw).unwrap();
        let pick = select_best_face(&path, 400).unwrap();
        assert_eq!(pick.index, 1);
        assert_eq!(pick.family1.as_deref(), Some("Heiti SC"));
        let _ = std::fs::remove_file(&path);
    }
}
