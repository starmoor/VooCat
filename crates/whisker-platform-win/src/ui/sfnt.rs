//! 纯 Rust 轻量 SFNT/TTC 字体 `name`/`OS/2` 表解析器，用于读取自定义字体族名并按简体中文与目标字重选择 TTC 字面索引。

use std::{fs::File, path::Path};

mod parse;
use parse::{inspect_face_meta, sfnt_offsets};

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

#[cfg(test)]
mod tests;
