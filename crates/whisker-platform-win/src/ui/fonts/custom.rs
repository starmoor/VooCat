//! 自定义字体目录扫描、私有加载（`FR_PRIVATE`：苹方私人模式 + MiSans/HarmonyOS Sans 免费商用模式 + 手动切换）与菜单字体打开辅助。

use std::{
    collections::{BTreeMap, HashSet},
    fs,
    path::{Path, PathBuf},
};

use whisker_render::text::Font;
use windows::Win32::Graphics::Gdi::{AddFontResourceExW, FR_PRIVATE};
use windows::core::PCWSTR;

use crate::to_wide;

use super::super::sfnt;
use super::registry::{
    self, PINGFANG_DEFAULT_WEIGHT, custom_font_dirs, enum_installed_families, resolve_gdi_face,
    synthetic_embolden,
};
use super::{FontChoice, FontSource, PrivateFontGuard, commit_font};

/// 不限制本地自定义字体文件体积（支持完整原版 75MB `PingFang.ttc` 直接加载）。
const MAX_OWNED_FONT_BYTES: u64 = u64::MAX;
const MAX_CUSTOM_FONTS: usize = 64;
const MAX_CUSTOM_SCAN_ENTRIES: usize = 512;

fn collect_custom_font_files() -> Vec<(String, PathBuf)> {
    let mut files: Vec<(String, PathBuf)> = Vec::new();
    let mut seen_keys = HashSet::new();
    for dir in custom_font_dirs() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten().take(MAX_CUSTOM_SCAN_ENTRIES) {
            if files.len() >= MAX_CUSTOM_FONTS {
                break;
            }
            let path = entry.path();
            if !registry::is_supported_font_ext(&path)
                || !entry.metadata().is_ok_and(|m| m.is_file() && m.len() > 0)
            {
                continue;
            }
            let key = path.to_string_lossy().to_ascii_lowercase();
            if seen_keys.insert(key) {
                files.push((entry.file_name().to_string_lossy().into_owned(), path));
            }
        }
        if files.len() >= MAX_CUSTOM_FONTS {
            break;
        }
    }
    files.sort_by_key(|(name, _)| name.to_ascii_lowercase());
    files
}

fn family_group_name(filename: &str, path: &Path) -> String {
    if let Some(pick) = sfnt::select_best_face(path, 400)
        && let Some(name) = pick.family16.or(pick.family1)
        && !name.trim().is_empty()
    {
        return name.trim().to_string();
    }
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(filename);
    stem.split(['-', '_'])
        .next()
        .unwrap_or(stem)
        .trim()
        .to_string()
}

/// 枚举本地 `fonts/` 目录下的可用字体候选项（同家族多字重文件自动合并为一个选项）。
pub(super) fn list_custom_choices() -> Vec<FontChoice> {
    let mut groups: BTreeMap<String, (String, Vec<PathBuf>, Vec<String>)> = BTreeMap::new();
    for (filename, path) in collect_custom_font_files() {
        let family = family_group_name(&filename, &path);
        let group_key = format!("custom:{}", family.to_ascii_lowercase());
        let entry = groups
            .entry(group_key)
            .or_insert_with(|| (family, Vec::new(), Vec::new()));
        entry.1.push(path);
        entry.2.push(filename);
    }
    groups
        .into_iter()
        .map(|(key, (family, paths, filenames))| {
            let label = if filenames.len() == 1 {
                format!("{family} [{}]", filenames[0])
            } else {
                format!("{family} [本地 · {}个文件]", filenames.len())
            };
            FontChoice {
                key,
                label,
                source: FontSource::Custom(paths),
            }
        })
        .collect()
}

/// 按指定字重加载一组本地自定义字体文件（TTC 选对应字面，多文件家族全量注册给 GDI）。
pub(super) fn apply_custom_paths(paths: &[PathBuf], key: String, weight: u16) -> bool {
    if paths.is_empty() {
        return false;
    }
    let mut best_idx = 0usize;
    let mut best_score = i32::MIN;
    let mut best_meta: Option<(String, Vec<String>, u32, bool)> = None;
    for (i, path) in paths.iter().enumerate() {
        let filename = path.file_name().and_then(|s| s.to_str()).unwrap_or("font");
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(filename)
            .to_string();
        let pick = sfnt::select_best_face(path, weight);
        let (face, candidates, idx, exact) = match pick {
            Some(p) => (
                p.family1.or(p.family16).unwrap_or(stem),
                p.all_names,
                p.index,
                p.exact_weight,
            ),
            None => (stem, Vec::new(), 0, false),
        };
        let lower = filename.to_ascii_lowercase();
        let mut score = if exact { 100 } else { 0 };
        if sfnt::is_ttc_path(path) {
            score += 20;
        }
        let file_weight = infer_filename_weight(&lower);
        score -= (i32::from(file_weight) - i32::from(weight)).abs() / 5;
        if score > best_score {
            best_score = score;
            best_idx = i;
            best_meta = Some((face, candidates, idx, exact));
        }
    }
    let Some((face, candidates, idx, exact)) = best_meta else {
        return false;
    };
    let mut ordered = Vec::with_capacity(paths.len());
    ordered.push(paths[best_idx].clone());
    for (i, p) in paths.iter().enumerate() {
        if i != best_idx {
            ordered.push(p.clone());
        }
    }
    let exact = exact || ordered.len() > 1;
    if let Some(prep) = prepare_custom(&ordered, &face, &candidates, idx, exact, weight) {
        commit_font(
            key,
            FontSource::Custom(paths.to_vec()),
            prep.face,
            weight,
            prep.embolden,
            prep.menu_font,
            prep.guard,
        );
        return true;
    }
    false
}

fn infer_filename_weight(lower: &str) -> u16 {
    if lower.contains("light") || lower.contains("thin") {
        300
    } else if lower.contains("semibold") || lower.contains("demibold") {
        600
    } else if lower.contains("bold") || lower.contains("heavy") {
        700
    } else if lower.contains("medium") {
        500
    } else {
        400
    }
}

/// 私人模式：检测到本地 `PingFang` 字体时优先启用原生 500 字重。
pub(super) fn try_load_custom_pingfang() -> bool {
    for choice in list_custom_choices() {
        if !registry::is_pingfang_choice(&choice.key, &choice.label) {
            continue;
        }
        if let FontSource::Custom(paths) = choice.source
            && apply_custom_paths(&paths, choice.key, PINGFANG_DEFAULT_WEIGHT)
        {
            return true;
        }
    }
    false
}

struct PreparedFont {
    face: String,
    menu_font: Option<Font>,
    embolden: f32,
    guard: Option<PrivateFontGuard>,
}

fn prepare_custom(
    paths: &[PathBuf],
    face: &str,
    candidates: &[String],
    index: u32,
    exact: bool,
    weight: u16,
) -> Option<PreparedFont> {
    let primary = paths.first()?;
    let font = open_menu_font(primary, index, false)?;
    let before = enum_installed_families();
    let mut wide_paths = Vec::with_capacity(paths.len());
    for path in paths {
        let Some(path_str) = path.to_str() else {
            continue;
        };
        let wide = to_wide(path_str);
        // SAFETY: `wide` 以 NUL 结尾，`FR_PRIVATE` 仅对当前进程可见且不写入系统字体。
        if unsafe { AddFontResourceExW(PCWSTR(wide.as_ptr()), FR_PRIVATE, None) } > 0 {
            wide_paths.push(wide);
        }
    }
    if wide_paths.is_empty() {
        return None;
    }
    let guard = PrivateFontGuard { wide_paths };
    let after = enum_installed_families();
    let resolved = resolve_gdi_face(&after, face)
        .or_else(|| candidates.iter().find_map(|c| resolve_gdi_face(&after, c)))
        .or_else(|| registry::pick_newly_registered_face(&before, &after))?;
    Some(PreparedFont {
        face: resolved,
        menu_font: Some(font),
        embolden: synthetic_embolden(weight, exact),
        guard: Some(guard),
    })
}

/// 仅对来自 `HKLM` 且经 `fs::canonicalize` 确认位于 `%WINDIR%\Fonts` 内的规范化路径走 `mmap`，
/// 其余（`HKCU` 用户级字体与本地 `fonts\` 目录）统一经 `Font::open_owned` 读入。
pub(super) fn open_menu_font(path: &Path, index: u32, allow_mmap: bool) -> Option<Font> {
    let res = if allow_mmap
        && let Some(canon) = registry::canonical_system_font_path(path)
        && let Some(canon_str) = canon.to_str()
    {
        Font::open(canon_str, index)
    } else {
        Font::open_owned(path.to_str()?, index, MAX_OWNED_FONT_BYTES)
    };
    res.ok()
}
