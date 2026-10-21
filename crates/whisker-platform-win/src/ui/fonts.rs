//! Windows UI 字体方案 A（纯内存临时切换）：扫描苹果风系统候选字体、`AppDirs` 字体目录与程序旁 `fonts\`，支持实时字重调节与大体积 TTC 简体选面。
//! 仅作用于原生 Win32 控件与自绘弹出菜单，不安装到系统，也不改动猫头顶气泡的 `app.font`；任何失败均回退 `Microsoft YaHei UI`。

use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
};

use whisker_render::text::Font;
use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::Graphics::Gdi::{
    AddFontResourceExW, DEFAULT_CHARSET, EnumFontFamiliesExW, FR_PRIVATE, GetDC, LOGFONTW,
    ReleaseDC, RemoveFontResourceExW, TEXTMETRICW,
};
use windows::core::PCWSTR;

use crate::to_wide;

use super::sfnt;

mod registry;

/// 默认 Windows UI 字体族名（失败时的强制回退目标）。
pub(crate) const DEFAULT_FACE: &str = "Microsoft YaHei UI";
/// 默认字体项稳定键。
pub(crate) const DEFAULT_KEY: &str = "default";
/// 默认字重（常规 400）及可选档位。
pub(crate) const DEFAULT_WEIGHT: u16 = 400;
pub(crate) const DEFAULT_WEIGHT_INDEX: usize = 1;
pub(crate) const WEIGHT_STEPS: [(u16, &str); 5] = [
    (300, "细体 300"),
    (400, "常规 400"),
    (500, "中等 500"),
    (600, "半粗 600"),
    (700, "粗体 700"),
];

use registry::{CANDIDATE_FAMILIES, custom_font_dirs, synthetic_embolden};
const MAX_OWNED_FONT_BYTES: u64 = 128 * 1024 * 1024;
const MAX_CUSTOM_FONTS: usize = 64;
const MAX_CUSTOM_SCAN_ENTRIES: usize = 512;
const LF_FACESIZE_MAX: usize = 31;

/// 字体候选来源。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum FontSource {
    Default,
    System {
        face: String,
        path: Option<PathBuf>,
        index: u32,
        from_hklm: bool,
    },
    Custom {
        face: String,
        candidates: Vec<String>,
        path: PathBuf,
        index: u32,
    },
}

/// 调试窗口下拉框展示的单条字体候选。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FontChoice {
    pub(crate) label: String,
    pub(crate) key: String,
    pub(crate) source: FontSource,
}

impl FontChoice {
    pub(crate) fn default_choice() -> Self {
        Self {
            label: format!("默认 · {DEFAULT_FACE}"),
            key: DEFAULT_KEY.to_string(),
            source: FontSource::Default,
        }
    }
}

struct PrivateFontGuard {
    wide_path: Vec<u16>,
}

impl Drop for PrivateFontGuard {
    fn drop(&mut self) {
        // SAFETY: 仅卸载本结构体曾通过 `AddFontResourceExW(..., FR_PRIVATE, None)` 成功注册的路径。
        unsafe {
            let _ = RemoveFontResourceExW(PCWSTR(self.wide_path.as_ptr()), FR_PRIVATE.0, None);
        }
    }
}

struct FontManager {
    active_face: String,
    active_key: String,
    active_choice: FontChoice,
    active_weight: u16,
    /// 自绘菜单单文件字体缺少对应字重时的克制合成加粗强度（`0.0..=1.0`）。
    menu_embolden: f32,
    /// 自绘菜单使用的字体缓存；`None` 表示尚未惰性加载。
    menu_font: Option<Option<Font>>,
    private_guard: Option<PrivateFontGuard>,
}

impl Default for FontManager {
    fn default() -> Self {
        Self {
            active_face: DEFAULT_FACE.to_string(),
            active_key: DEFAULT_KEY.to_string(),
            active_choice: FontChoice::default_choice(),
            active_weight: DEFAULT_WEIGHT,
            menu_embolden: 0.0,
            menu_font: None,
            private_guard: None,
        }
    }
}

thread_local! {
    static FONT_MGR: RefCell<FontManager> = RefCell::new(FontManager::default());
}

fn read_mgr<R>(f: impl FnOnce(&FontManager) -> R) -> Option<R> {
    FONT_MGR
        .try_with(|c| c.try_borrow().ok().map(|m| f(&m)))
        .ok()
        .flatten()
}

/// 返回当前生效的 Win32 GDI 字体族名。
pub(crate) fn active_face() -> String {
    read_mgr(|m| m.active_face.clone()).unwrap_or_else(|| DEFAULT_FACE.to_string())
}

/// 返回当前生效字体项的稳定键。
pub(crate) fn active_key() -> String {
    read_mgr(|m| m.active_key.clone()).unwrap_or_else(|| DEFAULT_KEY.to_string())
}

/// 返回当前生效的 UI 字重（300..=700，默认 400）。
pub(crate) fn active_weight() -> u16 {
    read_mgr(|m| m.active_weight).unwrap_or(DEFAULT_WEIGHT)
}

/// 返回当前字重在 `WEIGHT_STEPS` 中的索引。
pub(crate) fn active_weight_index() -> usize {
    let w = active_weight();
    WEIGHT_STEPS
        .iter()
        .position(|&(step, _)| step == w)
        .unwrap_or(DEFAULT_WEIGHT_INDEX)
}

/// 返回自绘弹出菜单当前应使用的克制合成加粗强度（`0.0` 表示已匹配真实字重文件或常规/细体）。
pub(crate) fn menu_embolden() -> f32 {
    read_mgr(|m| m.menu_embolden).unwrap_or(0.0)
}

/// 使用当前缓存的菜单字体执行回调；若尚未加载则先在无借用下惰性加载，再以共享只读借用执行回调。
pub(crate) fn with_menu_font<R>(f: impl FnOnce(&Font) -> R) -> Option<R> {
    FONT_MGR
        .try_with(|cell| {
            if cell.try_borrow().ok()?.menu_font.is_none() {
                let loaded = Font::load_system().ok();
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    guard.menu_font.get_or_insert(loaded);
                }
            }
            let guard = cell.try_borrow().ok()?;
            guard.menu_font.as_ref()?.as_ref().map(f)
        })
        .ok()
        .flatten()
}

/// 扫描默认项、Windows 已装候选字体，以及 `%VOOCAT_HOME%\fonts\` 与程序旁 `fonts\` 目录。
pub(crate) fn scan_choices() -> Vec<FontChoice> {
    let mut out = vec![FontChoice::default_choice()];
    let installed = enum_installed_families();
    let reg_fonts = registry::read_registry_fonts();
    for family in CANDIDATE_FAMILIES {
        if !installed.contains_key(&family.to_ascii_lowercase()) {
            continue;
        }
        let (path, from_hklm) =
            match registry::match_registry_font_for_weight(family, DEFAULT_WEIGHT, &reg_fonts) {
                Some((p, hklm, _)) => (Some(p), hklm),
                None => (None, false),
            };
        let index = path.as_deref().map_or(0, |p| {
            sfnt::find_ttc_index_for_weight(p, family, DEFAULT_WEIGHT)
        });
        let label = if path.is_some() {
            family.to_string()
        } else {
            format!("{family}（仅控件，菜单沿用雅黑）")
        };
        out.push(FontChoice {
            label,
            key: format!("sys:{family}"),
            source: FontSource::System {
                face: family.to_string(),
                path,
                index,
                from_hklm,
            },
        });
    }
    scan_custom_dirs(&mut out);
    out
}

fn scan_custom_dirs(out: &mut Vec<FontChoice>) {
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
    for (filename, path) in files {
        let pick = sfnt::select_best_face(&path, DEFAULT_WEIGHT);
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(&filename)
            .to_string();
        let (face, candidates, index) = match pick {
            Some(p) => (
                p.family1.or(p.family16).unwrap_or(stem),
                p.all_names,
                p.index,
            ),
            None => (stem, Vec::new(), 0),
        };
        let label = format!("{face} [{filename}]");
        let key = format!("file:{}", path.to_string_lossy().to_ascii_lowercase());
        out.push(FontChoice {
            label,
            key,
            source: FontSource::Custom {
                face,
                candidates,
                path,
                index,
            },
        });
    }
}

/// 切换当前 UI 字体并热更新全部已打开窗口与自绘菜单；失败时自动回退至 `Microsoft YaHei UI`。
pub(crate) fn select(choice: &FontChoice) -> Result<String, String> {
    if active_key() == choice.key {
        return Ok(format!("当前已使用字体：{}", choice.label));
    }
    let weight = active_weight();
    match prepare_font(choice, weight) {
        Ok(prep) => {
            let note = prep.note;
            commit_font(
                prep.face,
                prep.key,
                choice.clone(),
                weight,
                prep.embolden,
                prep.menu_font,
                prep.guard,
            );
            Ok(note)
        }
        Err(reason) => {
            reset_to_default_inner();
            Err(format!("字体切换失败（{reason}），已回退 {DEFAULT_FACE}"))
        }
    }
}

/// 切换纯内存 UI 字重（300..=700），优先匹配同族字重文件，单文件字体自动启用克制合成加粗。
pub(crate) fn set_weight(weight: u16) -> String {
    let clamped = WEIGHT_STEPS
        .iter()
        .min_by_key(|&&(s, _)| (i32::from(s) - i32::from(weight)).abs())
        .map_or(DEFAULT_WEIGHT, |&(s, _)| s);
    let label = WEIGHT_STEPS
        .iter()
        .find_map(|&(s, l)| (s == clamped).then_some(l))
        .unwrap_or("常规 400");
    if active_weight() == clamped {
        return format!("当前已使用字重：{label}");
    }
    let choice = read_mgr(|m| m.active_choice.clone()).unwrap_or_else(FontChoice::default_choice);
    let (next_menu_font, next_embolden, matched_file) =
        reload_menu_font_for_weight(&choice, clamped);
    let old_font = FONT_MGR
        .try_with(|cell| {
            let mut mgr = cell.try_borrow_mut().ok()?;
            mgr.active_weight = clamped;
            mgr.menu_embolden = next_embolden;
            next_menu_font.and_then(|f| mgr.menu_font.replace(Some(f)))
        })
        .ok()
        .flatten();
    super::broadcast_appearance_change(true);
    drop(old_font);
    if matched_file {
        format!("已切换 UI 字重：{label}（已匹配真实字重文件）")
    } else if next_embolden > 0.0 {
        format!("已切换 UI 字重：{label}（菜单已启用轻度合成加粗）")
    } else {
        format!("已切换 UI 字重：{label}")
    }
}

/// 强制切回默认 `Microsoft YaHei UI` 与常规字重（400），并释放私有字体注册。
pub(crate) fn reset_default() {
    if active_key() != DEFAULT_KEY || active_weight() != DEFAULT_WEIGHT {
        reset_to_default_inner();
    }
}

/// 退出清理：卸载私有字体并释放缓存的菜单字体（须在所有 UI 窗口销毁后调用）。
pub(crate) fn cleanup() {
    let _ = FONT_MGR.try_with(|cell| {
        if let Ok(mut mgr) = cell.try_borrow_mut() {
            *mgr = FontManager::default();
        }
    });
}

fn reset_to_default_inner() {
    commit_font(
        DEFAULT_FACE.to_string(),
        DEFAULT_KEY.to_string(),
        FontChoice::default_choice(),
        DEFAULT_WEIGHT,
        0.0,
        Font::load_system().ok(),
        None,
    );
}

fn commit_font(
    face: String,
    key: String,
    choice: FontChoice,
    weight: u16,
    embolden: f32,
    menu_font: Option<Font>,
    next_guard: Option<PrivateFontGuard>,
) {
    let old = FONT_MGR
        .try_with(|cell| {
            let mut mgr = cell.try_borrow_mut().ok()?;
            mgr.active_face = face;
            mgr.active_key = key;
            mgr.active_choice = choice;
            mgr.active_weight = weight;
            mgr.menu_embolden = embolden;
            let old_font = mgr.menu_font.replace(menu_font);
            let old_guard = std::mem::replace(&mut mgr.private_guard, next_guard);
            Some((old_font, old_guard))
        })
        .ok()
        .flatten();
    // 先让所有窗口换上新 HFONT 并丢弃旧 UiFonts，再 RemoveFontResourceExW 与释放旧菜单字体。
    super::broadcast_appearance_change(true);
    drop(old);
}

/// 按字重查找系统族的对应菜单字体；返回 `(Option<Font>, embolden, matched_real_weight)`。
fn load_family_menu_font(family: &str, weight: u16) -> (Option<Font>, f32, bool) {
    let reg_fonts = registry::read_registry_fonts();
    if let Some((path, from_hklm, exact)) =
        registry::match_registry_font_for_weight(family, weight, &reg_fonts)
    {
        let idx = sfnt::find_ttc_index_for_weight(&path, family, weight);
        if let Ok(font) = open_menu_font(&path, idx, from_hklm) {
            return (Some(font), synthetic_embolden(weight, exact), exact);
        }
    }
    (None, synthetic_embolden(weight, false), false)
}

fn reload_menu_font_for_weight(choice: &FontChoice, weight: u16) -> (Option<Font>, f32, bool) {
    match &choice.source {
        FontSource::Default => match load_family_menu_font(DEFAULT_FACE, weight) {
            (Some(f), emb, exact) => (Some(f), emb, exact),
            _ => (
                Font::load_system().ok(),
                synthetic_embolden(weight, false),
                false,
            ),
        },
        FontSource::System { face, .. } => load_family_menu_font(face, weight),
        FontSource::Custom { path, .. } => {
            if sfnt::is_ttc_path(path)
                && let Some(p) = sfnt::select_best_face(path, weight)
                && let Ok(f) = open_menu_font(path, p.index, false)
            {
                return (
                    Some(f),
                    synthetic_embolden(weight, p.exact_weight),
                    p.exact_weight,
                );
            }
            (None, synthetic_embolden(weight, false), false)
        }
    }
}

struct PreparedFont {
    face: String,
    key: String,
    menu_font: Option<Font>,
    embolden: f32,
    guard: Option<PrivateFontGuard>,
    note: String,
}

fn prepare_font(choice: &FontChoice, weight: u16) -> Result<PreparedFont, String> {
    match &choice.source {
        FontSource::Default => {
            let (font, embolden, _) = reload_menu_font_for_weight(choice, weight);
            Ok(PreparedFont {
                face: DEFAULT_FACE.to_string(),
                key: DEFAULT_KEY.to_string(),
                menu_font: font,
                embolden,
                guard: None,
                note: format!("已恢复默认字体：{DEFAULT_FACE}"),
            })
        }
        FontSource::System {
            face,
            path,
            index,
            from_hklm,
        } => {
            let resolved = resolve_gdi_face(&enum_installed_families(), face)
                .ok_or_else(|| format!("系统未安装 {face}"))?;
            let (weighted_font, embolden, _) = load_family_menu_font(face, weight);
            let (menu_font, emb, note) = if let Some(font) = weighted_font {
                (Some(font), embolden, format!("已切换字体：{face}"))
            } else if let Some(p) = path {
                (
                    Some(open_menu_font(p, *index, *from_hklm)?),
                    synthetic_embolden(weight, false),
                    format!("已切换字体：{face}"),
                )
            } else {
                (
                    Font::load_system().ok(),
                    synthetic_embolden(weight, false),
                    format!("已切换原生控件字体：{face}（未定位到文件，菜单沿用系统默认）"),
                )
            };
            Ok(PreparedFont {
                face: resolved,
                key: choice.key.clone(),
                menu_font,
                embolden: emb,
                guard: None,
                note,
            })
        }
        FontSource::Custom {
            face,
            candidates,
            path,
            index,
        } => {
            let (idx, exact) = if sfnt::is_ttc_path(path)
                && let Some(p) = sfnt::select_best_face(path, weight)
            {
                (p.index, p.exact_weight)
            } else {
                (*index, false)
            };
            let font = open_menu_font(path, idx, false)?;
            let s = path
                .to_str()
                .ok_or_else(|| "字体路径含无效 UTF-8".to_string())?;
            let wide_path = to_wide(s);
            let before = enum_installed_families();
            // SAFETY: `wide_path` 以 NUL 结尾，`FR_PRIVATE` 仅对当前进程可见且不写入系统字体。
            if unsafe { AddFontResourceExW(PCWSTR(wide_path.as_ptr()), FR_PRIVATE, None) } <= 0 {
                return Err("AddFontResourceExW 注册失败".to_string());
            }
            let guard = PrivateFontGuard { wide_path };
            let after = enum_installed_families();
            let resolved = resolve_gdi_face(&after, face)
                .or_else(|| candidates.iter().find_map(|c| resolve_gdi_face(&after, c)))
                .or_else(|| registry::pick_newly_registered_face(&before, &after))
                .ok_or_else(|| format!("GDI 未识别族名 {face}"))?;
            Ok(PreparedFont {
                face: resolved.clone(),
                key: choice.key.clone(),
                menu_font: Some(font),
                embolden: synthetic_embolden(weight, exact),
                guard: Some(guard),
                note: format!("已加载私有字体：{resolved}"),
            })
        }
    }
}

fn enum_installed_families() -> HashMap<String, String> {
    let mut map = HashMap::new();
    // SAFETY: 取屏幕 DC 仅用于只读字体枚举，结束后立即归还。
    unsafe {
        let hdc = GetDC(Some(HWND::default()));
        if hdc.is_invalid() {
            return map;
        }
        let lf = LOGFONTW {
            lfCharSet: DEFAULT_CHARSET,
            ..Default::default()
        };
        let ptr = (&mut map as *mut HashMap<String, String>) as isize;
        let _ = EnumFontFamiliesExW(hdc, &lf, Some(enum_font_cb), LPARAM(ptr), 0);
        ReleaseDC(Some(HWND::default()), hdc);
    }
    map
}

/// 按 `LOGFONTW::lfFaceName` 上限（31 个 UTF-16 码元）截断后匹配已安装族名并返回 GDI 原始名称。
fn resolve_gdi_face(installed: &HashMap<String, String>, face: &str) -> Option<String> {
    let units: Vec<u16> = face.encode_utf16().take(LF_FACESIZE_MAX).collect();
    let truncated = String::from_utf16_lossy(&units);
    installed.get(&truncated.to_ascii_lowercase()).cloned()
}

unsafe extern "system" fn enum_font_cb(
    lpelfe: *const LOGFONTW,
    _lpntme: *const TEXTMETRICW,
    _font_type: u32,
    lparam: LPARAM,
) -> i32 {
    if lpelfe.is_null() || lparam.0 == 0 {
        return 1;
    }
    let _ = std::panic::catch_unwind(|| unsafe {
        let raw = &(*lpelfe).lfFaceName;
        let len = raw.iter().position(|&c| c == 0).unwrap_or(raw.len());
        if len == 0 {
            return;
        }
        let name = String::from_utf16_lossy(&raw[..len]);
        if !name.starts_with('@') {
            let map = &mut *(lparam.0 as *mut HashMap<String, String>);
            map.entry(name.to_ascii_lowercase()).or_insert(name);
        }
    });
    1
}

/// 仅对来自 `HKLM` 且经 `fs::canonicalize` 确认位于 `%WINDIR%\Fonts` 内的规范化路径走 `mmap`，
/// 其余（`HKCU` 用户级字体与本地 `fonts\` 目录）统一经 `Font::open_owned` 受限读入。
fn open_menu_font(path: &Path, index: u32, allow_mmap: bool) -> Result<Font, String> {
    let res = if allow_mmap
        && let Some(canon) = registry::canonical_system_font_path(path)
        && let Some(canon_str) = canon.to_str()
    {
        Font::open(canon_str, index)
    } else {
        let s = path
            .to_str()
            .ok_or_else(|| "字体路径含无效 UTF-8".to_string())?;
        Font::open_owned(s, index, MAX_OWNED_FONT_BYTES)
    };
    res.map_err(|e| format!("加载菜单字体失败：{e}"))
}
