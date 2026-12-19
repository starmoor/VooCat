//! 自定义字体目录扫描、苹方私有加载（`FR_PRIVATE`）与菜单字体受限打开辅助。

use std::{
    collections::HashSet,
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
use super::{PrivateFontGuard, commit_font};

const MAX_OWNED_FONT_BYTES: u64 = 64 * 1024 * 1024;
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

pub(super) fn try_load_custom_pingfang() -> bool {
    let weight = PINGFANG_DEFAULT_WEIGHT;
    for (filename, path) in collect_custom_font_files() {
        let pick = sfnt::select_best_face(&path, weight);
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(&filename)
            .to_string();
        let (face, candidates, idx, exact) = match pick {
            Some(p) => (
                p.family1.or(p.family16).unwrap_or(stem),
                p.all_names,
                p.index,
                p.exact_weight,
            ),
            None => (stem, Vec::new(), 0, false),
        };
        let key = format!("file:{}", path.to_string_lossy().to_ascii_lowercase());
        let label = format!("{face} [{filename}]");
        if !registry::is_pingfang_choice(&key, &label) {
            continue;
        }
        let exact = exact && sfnt::is_ttc_path(&path);
        if let Some(prep) = prepare_custom(&path, &face, &candidates, idx, exact, weight) {
            commit_font(prep.face, weight, prep.embolden, prep.menu_font, prep.guard);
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
    path: &Path,
    face: &str,
    candidates: &[String],
    index: u32,
    exact: bool,
    weight: u16,
) -> Option<PreparedFont> {
    let font = open_menu_font(path, index, false)?;
    let wide_path = to_wide(path.to_str()?);
    let before = enum_installed_families();
    // SAFETY: `wide_path` 以 NUL 结尾，`FR_PRIVATE` 仅对当前进程可见且不写入系统字体。
    if unsafe { AddFontResourceExW(PCWSTR(wide_path.as_ptr()), FR_PRIVATE, None) } <= 0 {
        return None;
    }
    let guard = PrivateFontGuard { wide_path };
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
/// 其余（`HKCU` 用户级字体与本地 `fonts\` 目录）统一经 `Font::open_owned` 受限读入。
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
