//! 字体族名匹配打分、字重后缀推断与合成加粗强度计算。

use std::path::PathBuf;

use super::RegFont;

/// 按目标字重（300..=700）在注册表字体中匹配最接近的文件。
/// 返回 `(路径, 是否来自 HKLM, 是否命中真实目标字重)`。
pub(in crate::ui::fonts) fn match_registry_font_for_weight(
    family: &str,
    target_weight: u16,
    entries: &[RegFont],
) -> Option<(PathBuf, bool, bool)> {
    let needle = family.to_ascii_lowercase();
    let mut best: Option<(i32, bool, &RegFont)> = None;
    for entry in entries {
        let Some((score, exact)) = score_font_name_for_weight(&needle, &entry.name, target_weight)
        else {
            continue;
        };
        if !entry.path.is_file() {
            continue;
        }
        if best.is_none_or(|(bs, _, _)| score > bs) {
            best = Some((score, exact, entry));
        }
    }
    best.map(|(_, exact, e)| (e.path.clone(), e.from_hklm, exact))
}

pub(super) fn score_font_name_for_weight(
    needle_lower: &str,
    reg_name: &str,
    target_weight: u16,
) -> Option<(i32, bool)> {
    let lower = reg_name.to_ascii_lowercase();
    let clean = lower.split('(').next().unwrap_or(&lower).trim();
    clean
        .split('&')
        .filter_map(|part| score_single_face_for_weight(needle_lower, part.trim(), target_weight))
        .max_by_key(|(score, _)| *score)
}

fn score_single_face_for_weight(
    needle_lower: &str,
    clean: &str,
    target_weight: u16,
) -> Option<(i32, bool)> {
    if !clean.starts_with(needle_lower) {
        return None;
    }
    let rest = clean[needle_lower.len()..].trim();
    if !rest.is_empty() && !clean[needle_lower.len()..].starts_with([' ', '-']) {
        return None;
    }
    let penalized = ["italic", "oblique", "mono", "condensed", "narrow"]
        .iter()
        .any(|kw| rest.contains(kw));
    let face_weight = infer_weight_from_suffix(rest);
    let diff = (i32::from(face_weight) - i32::from(target_weight)).abs();
    let mut score = 100 - diff / 5;
    if target_weight == 400 && (rest.is_empty() || rest == "regular" || rest == "normal") {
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
    Some((score, exact))
}

fn infer_weight_from_suffix(rest: &str) -> u16 {
    if rest.contains("extralight") || rest.contains("ultralight") {
        250
    } else if rest.contains("thin") || rest.contains("hairline") {
        200
    } else if rest.contains("light") {
        300
    } else if rest.contains("semibold")
        || rest.contains("demibold")
        || rest.contains("semi")
        || rest.contains("demi")
    {
        600
    } else if rest.contains("extrabold")
        || rest.contains("ultrabold")
        || rest.contains("black")
        || rest.contains("heavy")
    {
        800
    } else if rest.contains("bold") {
        700
    } else if rest.contains("medium") {
        500
    } else {
        400
    }
}

pub(in crate::ui::fonts) const PINGFANG_DEFAULT_WEIGHT: u16 = 500;

/// 判断字体候选项是否为苹方（PingFang / 苹方），用于默认启用原生 500 字重与苹方专属比例。
pub(in crate::ui::fonts) fn is_pingfang_choice(key: &str, label: &str) -> bool {
    let k = key.to_ascii_lowercase();
    let l = label.to_ascii_lowercase();
    k.contains("pingfang") || l.contains("pingfang") || label.contains("苹方")
}

pub(in crate::ui::fonts) fn synthetic_embolden(weight: u16, exact_matched: bool) -> f32 {
    if exact_matched || weight <= 400 {
        0.0
    } else if weight <= 550 {
        0.35
    } else if weight <= 650 {
        0.62
    } else {
        0.88
    }
}
