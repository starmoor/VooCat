//! Windows UI 字体方案 A（纯内存临时切换）：扫描系统候选字体与 `%VOOCAT_HOME%\fonts\`，经 `FR_PRIVATE` 与系统目录 `mmap` / 用户目录受限读入实时切换。
//! 仅作用于原生 Win32 控件与自绘弹出菜单，不安装到系统，也不改动猫头顶气泡的 `app.font`；任何失败均回退 `Microsoft YaHei UI`。

use std::{
    cell::RefCell,
    collections::HashSet,
    env, fs,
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

const CANDIDATE_FAMILIES: [&str; 5] = [
    "Noto Sans SC",
    "IBM Plex Sans SC",
    "LXGW Neo XiHei",
    "HarmonyOS Sans SC",
    "MiSans",
];
const MAX_OWNED_FONT_BYTES: u64 = 64 * 1024 * 1024;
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
        alt_face: Option<String>,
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
    /// 自绘菜单使用的字体缓存；`None` 表示尚未惰性加载。
    menu_font: Option<Option<Font>>,
    private_guard: Option<PrivateFontGuard>,
}

impl Default for FontManager {
    fn default() -> Self {
        Self {
            active_face: DEFAULT_FACE.to_string(),
            active_key: DEFAULT_KEY.to_string(),
            menu_font: None,
            private_guard: None,
        }
    }
}

thread_local! {
    static FONT_MGR: RefCell<FontManager> = RefCell::new(FontManager::default());
}

/// 返回当前生效的 Win32 GDI 字体族名。
pub(crate) fn active_face() -> String {
    FONT_MGR
        .try_with(|c| c.borrow().active_face.clone())
        .unwrap_or_else(|_| DEFAULT_FACE.to_string())
}

/// 返回当前生效字体项的稳定键。
pub(crate) fn active_key() -> String {
    FONT_MGR
        .try_with(|c| c.borrow().active_key.clone())
        .unwrap_or_else(|_| DEFAULT_KEY.to_string())
}

/// 使用当前缓存的菜单字体执行回调；若尚未加载则惰性加载系统默认字体。
pub(crate) fn with_menu_font<R>(f: impl FnOnce(&Font) -> R) -> Option<R> {
    FONT_MGR
        .try_with(|cell| {
            let mut guard = cell.try_borrow_mut().ok()?;
            let slot = guard
                .menu_font
                .get_or_insert_with(|| Font::load_system().ok());
            slot.as_ref().map(f)
        })
        .ok()
        .flatten()
}

/// 扫描默认项、Windows 已装候选字体与 `%VOOCAT_HOME%\fonts\` 下的字体文件。
pub(crate) fn scan_choices() -> Vec<FontChoice> {
    let mut out = vec![FontChoice::default_choice()];
    let installed = enum_installed_families();
    let reg_fonts = registry::read_registry_fonts();
    for family in CANDIDATE_FAMILIES {
        if !installed.contains(&family.to_ascii_lowercase()) {
            continue;
        }
        let (path, from_hklm) = match registry::match_registry_font(family, &reg_fonts) {
            Some((p, hklm)) => (Some(p), hklm),
            None => (None, false),
        };
        let index = path
            .as_deref()
            .map_or(0, |p| sfnt::find_ttc_index(p, family));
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
    scan_custom_dir(&mut out);
    out
}

fn scan_custom_dir(out: &mut Vec<FontChoice>) {
    let Some(home) = env::var_os("VOOCAT_HOME").filter(|v| !v.is_empty()) else {
        return;
    };
    let dir = PathBuf::from(home).join("fonts");
    let Ok(entries) = fs::read_dir(&dir) else {
        return;
    };
    let mut files: Vec<(String, PathBuf)> = Vec::new();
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
        files.push((entry.file_name().to_string_lossy().into_owned(), path));
    }
    files.sort_by_key(|(name, _)| name.to_ascii_lowercase());
    for (filename, path) in files {
        let names = sfnt::inspect_names(&path, 0);
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(&filename)
            .to_string();
        let (face, alt_face) = match names {
            Some((Some(f1), f16)) => (f1, f16),
            Some((None, Some(f16))) => (f16, None),
            _ => (stem, None),
        };
        let label = format!("{face} [{filename}]");
        let key = format!("file:{}", path.to_string_lossy().to_ascii_lowercase());
        out.push(FontChoice {
            label,
            key,
            source: FontSource::Custom {
                face,
                alt_face,
                path,
                index: 0,
            },
        });
    }
}

/// 切换当前 UI 字体并热更新全部已打开窗口与自绘菜单；失败时自动回退至 `Microsoft YaHei UI`。
pub(crate) fn select(choice: &FontChoice) -> Result<String, String> {
    if active_key() == choice.key {
        return Ok(format!("当前已使用字体：{}", choice.label));
    }
    match prepare_font(choice) {
        Ok((face, key, menu_font, guard, note)) => {
            commit_font(face, key, menu_font, guard);
            Ok(note)
        }
        Err(reason) => {
            reset_to_default_inner();
            Err(format!("字体切换失败（{reason}），已回退 {DEFAULT_FACE}"))
        }
    }
}

/// 强制切回默认 `Microsoft YaHei UI` 并释放私有字体注册。
pub(crate) fn reset_default() {
    if active_key() != DEFAULT_KEY {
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
        Font::load_system().ok(),
        None,
    );
}

fn commit_font(
    face: String,
    key: String,
    menu_font: Option<Font>,
    next_guard: Option<PrivateFontGuard>,
) {
    let old = FONT_MGR
        .try_with(|cell| {
            let mut mgr = cell.borrow_mut();
            mgr.active_face = face;
            mgr.active_key = key;
            let old_font = mgr.menu_font.replace(menu_font);
            let old_guard = std::mem::replace(&mut mgr.private_guard, next_guard);
            (old_font, old_guard)
        })
        .ok();
    // 先让所有窗口换上新 HFONT 并丢弃旧 UiFonts，再 RemoveFontResourceExW 与释放旧菜单字体。
    super::broadcast_appearance_change(true);
    drop(old);
}

type PreparedFont = (
    String,
    String,
    Option<Font>,
    Option<PrivateFontGuard>,
    String,
);

fn prepare_font(choice: &FontChoice) -> Result<PreparedFont, String> {
    match &choice.source {
        FontSource::Default => Ok((
            DEFAULT_FACE.to_string(),
            DEFAULT_KEY.to_string(),
            Font::load_system().ok(),
            None,
            format!("已恢复默认字体：{DEFAULT_FACE}"),
        )),
        FontSource::System {
            face,
            path,
            index,
            from_hklm,
        } => {
            let resolved = resolve_gdi_face(&enum_installed_families(), face)
                .ok_or_else(|| format!("系统未安装 {face}"))?;
            let (menu_font, note) = match path {
                Some(p) => (
                    Some(open_menu_font(p, *index, *from_hklm)?),
                    format!("已切换字体：{face}"),
                ),
                None => (
                    Font::load_system().ok(),
                    format!("已切换原生控件字体：{face}（未定位到文件，菜单沿用系统默认）"),
                ),
            };
            Ok((resolved, choice.key.clone(), menu_font, None, note))
        }
        FontSource::Custom {
            face,
            alt_face,
            path,
            index,
        } => {
            let font = open_menu_font(path, *index, false)?;
            let s = path
                .to_str()
                .ok_or_else(|| "字体路径含无效 UTF-8".to_string())?;
            let wide_path = to_wide(s);
            // SAFETY: `wide_path` 以 NUL 结尾，`FR_PRIVATE` 仅对当前进程可见且不写入系统字体。
            let added = unsafe { AddFontResourceExW(PCWSTR(wide_path.as_ptr()), FR_PRIVATE, None) };
            if added <= 0 {
                return Err("AddFontResourceExW 注册失败".to_string());
            }
            let guard = PrivateFontGuard { wide_path };
            let installed = enum_installed_families();
            let resolved = resolve_gdi_face(&installed, face)
                .or_else(|| {
                    alt_face
                        .as_deref()
                        .and_then(|alt| resolve_gdi_face(&installed, alt))
                })
                .ok_or_else(|| format!("GDI 未识别族名 {face}"))?;
            Ok((
                resolved.clone(),
                choice.key.clone(),
                Some(font),
                Some(guard),
                format!("已加载私有字体：{resolved}"),
            ))
        }
    }
}

fn enum_installed_families() -> HashSet<String> {
    let mut set = HashSet::new();
    // SAFETY: 取屏幕 DC 仅用于只读字体枚举，结束后立即归还。
    unsafe {
        let hdc = GetDC(Some(HWND::default()));
        if hdc.is_invalid() {
            return set;
        }
        let lf = LOGFONTW {
            lfCharSet: DEFAULT_CHARSET,
            ..Default::default()
        };
        let ptr = (&mut set as *mut HashSet<String>) as isize;
        let _ = EnumFontFamiliesExW(hdc, &lf, Some(enum_font_cb), LPARAM(ptr), 0);
        ReleaseDC(Some(HWND::default()), hdc);
    }
    set
}

/// 按 `LOGFONTW::lfFaceName` 上限（31 个 UTF-16 码元）截断后匹配已安装族名。
fn resolve_gdi_face(installed: &HashSet<String>, face: &str) -> Option<String> {
    let units: Vec<u16> = face.encode_utf16().take(LF_FACESIZE_MAX).collect();
    let truncated = String::from_utf16_lossy(&units);
    installed
        .contains(&truncated.to_ascii_lowercase())
        .then_some(truncated)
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
            let set = &mut *(lparam.0 as *mut HashSet<String>);
            set.insert(name.to_ascii_lowercase());
        }
    });
    1
}

/// 仅对来自 `HKLM` 且经 `fs::canonicalize` 确认位于 `%WINDIR%\Fonts` 内的规范化路径走 `mmap`，
/// 其余（`HKCU` 用户级字体与 `%VOOCAT_HOME%\fonts\`）统一经 `Font::open_owned` 受限读入。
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
