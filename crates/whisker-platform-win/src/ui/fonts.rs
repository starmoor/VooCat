//! Windows UI 字体方案 A（纯内存临时切换）：扫描系统候选字体与 `%VOOCAT_HOME%\fonts\`，通过 `FR_PRIVATE` + `mmap` 实时切换。
//! 仅作用于原生 Win32 控件与自绘弹出菜单，不安装到系统，也不改动猫头顶气泡的 `app.font`；任何失败均回退 `Microsoft YaHei UI`。

use std::{
    cell::RefCell,
    collections::HashSet,
    env, fs,
    path::{Path, PathBuf},
};

use whisker_render::text::Font;
use windows::Win32::Foundation::{ERROR_MORE_DATA, HWND, LPARAM};
use windows::Win32::Graphics::Gdi::{
    AddFontResourceExW, DEFAULT_CHARSET, EnumFontFamiliesExW, FR_PRIVATE, GetDC, LOGFONTW,
    ReleaseDC, RemoveFontResourceExW, TEXTMETRICW,
};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, REG_EXPAND_SZ, REG_SZ, REG_VALUE_TYPE,
    RegCloseKey, RegEnumValueW, RegOpenKeyExW,
};
use windows::core::{PCWSTR, PWSTR, w};

use crate::to_wide;

use super::sfnt;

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
const FONTS_REG_KEY: PCWSTR = w!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\Fonts");

/// 字体候选来源。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum FontSource {
    Default,
    System {
        face: String,
        path: Option<PathBuf>,
        index: u32,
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
    /// 自绘菜单使用的 `mmap` 字体缓存；`None` 表示尚未惰性加载。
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

/// 使用当前缓存的 `mmap` 菜单字体执行回调；若尚未加载则惰性加载系统默认字体。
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
    let reg_fonts = read_registry_fonts();
    for family in CANDIDATE_FAMILIES {
        if !installed.contains(&family.to_ascii_lowercase()) {
            continue;
        }
        let path = match_registry_font(family, &reg_fonts);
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
    for entry in entries.flatten() {
        let path = entry.path();
        if !is_supported_font_ext(&path) {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if !meta.is_file() || meta.len() == 0 {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        files.push((name, path));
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

/// 退出清理：卸载私有字体并解除菜单字体 `mmap` 映射（须在所有 UI 窗口销毁后调用）。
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
    // 先让所有窗口换上新 HFONT 并丢弃旧 UiFonts，再 RemoveFontResourceExW 与解除旧 mmap。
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
        FontSource::System { face, path, index } => {
            if !is_family_installed(face) {
                return Err(format!("系统未安装 {face}"));
            }
            match path {
                Some(p) => {
                    let s = p
                        .to_str()
                        .ok_or_else(|| "字体路径含无效 UTF-8".to_string())?;
                    let font =
                        Font::open(s, *index).map_err(|e| format!("mmap 菜单字体失败：{e}"))?;
                    Ok((
                        face.clone(),
                        choice.key.clone(),
                        Some(font),
                        None,
                        format!("已切换字体：{face}"),
                    ))
                }
                None => Ok((
                    face.clone(),
                    choice.key.clone(),
                    Font::load_system().ok(),
                    None,
                    format!("已切换原生控件字体：{face}（未定位到文件，菜单沿用系统默认）"),
                )),
            }
        }
        FontSource::Custom {
            face,
            alt_face,
            path,
            index,
        } => {
            let s = path
                .to_str()
                .ok_or_else(|| "字体路径含无效 UTF-8".to_string())?;
            let font = Font::open(s, *index).map_err(|e| format!("无法解析字体：{e}"))?;
            let wide_path = to_wide(s);
            // SAFETY: `wide_path` 以 NUL 结尾，`FR_PRIVATE` 仅对当前进程可见且不写入系统字体。
            let added = unsafe { AddFontResourceExW(PCWSTR(wide_path.as_ptr()), FR_PRIVATE, None) };
            if added <= 0 {
                return Err("AddFontResourceExW 注册失败".to_string());
            }
            let guard = PrivateFontGuard { wide_path };
            let resolved = if is_family_installed(face) {
                face.clone()
            } else if let Some(alt) = alt_face
                && is_family_installed(alt)
            {
                alt.clone()
            } else {
                return Err(format!("GDI 未识别族名 {face}"));
            };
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

fn is_supported_font_ext(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        e.eq_ignore_ascii_case("ttf")
            || e.eq_ignore_ascii_case("otf")
            || e.eq_ignore_ascii_case("ttc")
    })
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

fn is_family_installed(face: &str) -> bool {
    enum_installed_families().contains(&face.to_ascii_lowercase())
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

fn read_registry_fonts() -> Vec<(String, PathBuf)> {
    let win_fonts = env::var_os("WINDIR")
        .filter(|v| !v.is_empty())
        .map(|v| PathBuf::from(v).join("Fonts"))
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows\Fonts"));
    let mut out = Vec::new();
    for root in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        read_registry_fonts_from(root, &win_fonts, &mut out);
    }
    out
}

fn read_registry_fonts_from(root: HKEY, base_dir: &Path, out: &mut Vec<(String, PathBuf)>) {
    let mut hkey = HKEY::default();
    let open = unsafe { RegOpenKeyExW(root, FONTS_REG_KEY, Some(0), KEY_READ, &mut hkey) };
    if open.is_err() {
        return;
    }
    let mut index = 0u32;
    let mut name_buf = vec![0u16; 256];
    let mut data_buf = vec![0u8; 1024];
    loop {
        let mut name_len = name_buf.len() as u32;
        let mut data_len = data_buf.len() as u32;
        let mut ty_raw = 0u32;
        let res = unsafe {
            RegEnumValueW(
                hkey,
                index,
                Some(PWSTR(name_buf.as_mut_ptr())),
                &mut name_len,
                None,
                Some(&mut ty_raw),
                Some(data_buf.as_mut_ptr()),
                Some(&mut data_len),
            )
        };
        let ty = REG_VALUE_TYPE(ty_raw);
        index += 1;
        if res == ERROR_MORE_DATA {
            continue;
        }
        if res.is_err() {
            break;
        }
        if ty != REG_SZ && ty != REG_EXPAND_SZ {
            continue;
        }
        let name = String::from_utf16_lossy(&name_buf[..(name_len as usize).min(name_buf.len())]);
        let units: Vec<u16> = data_buf[..(data_len as usize).min(data_buf.len())]
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .take_while(|&u| u != 0)
            .collect();
        let val = String::from_utf16_lossy(&units);
        let trimmed = val.trim();
        let expanded = if ty == REG_EXPAND_SZ || trimmed.starts_with('%') {
            expand_known_env(trimmed)
        } else {
            trimmed.to_string()
        };
        let raw_path = PathBuf::from(expanded);
        let full = if raw_path.is_absolute() {
            raw_path
        } else {
            base_dir.join(raw_path)
        };
        if is_supported_font_ext(&full) {
            out.push((name, full));
        }
    }
    unsafe {
        let _ = RegCloseKey(hkey);
    }
}

fn match_registry_font(family: &str, entries: &[(String, PathBuf)]) -> Option<PathBuf> {
    let needle = family.to_ascii_lowercase();
    let mut best: Option<(i32, &PathBuf)> = None;
    for (reg_name, path) in entries {
        let Some(score) = score_font_name(&needle, reg_name) else {
            continue;
        };
        if !path.is_file() {
            continue;
        }
        if best.is_none_or(|(bs, _)| score > bs) {
            best = Some((score, path));
        }
    }
    best.map(|(_, p)| p.clone())
}

fn expand_known_env(raw: &str) -> String {
    let Some(rest) = raw.strip_prefix('%') else {
        return raw.to_string();
    };
    let Some((var, tail)) = rest.split_once('%') else {
        return raw.to_string();
    };
    for allowed in ["LOCALAPPDATA", "WINDIR", "SystemRoot", "USERPROFILE"] {
        if var.eq_ignore_ascii_case(allowed)
            && let Some(val) = env::var_os(allowed).filter(|v| !v.is_empty())
        {
            return format!("{}{tail}", val.to_string_lossy());
        }
    }
    raw.to_string()
}

fn score_font_name(needle_lower: &str, reg_name: &str) -> Option<i32> {
    let lower = reg_name.to_ascii_lowercase();
    let clean = lower.split('(').next().unwrap_or(&lower).trim();
    clean
        .split('&')
        .filter_map(|part| score_single_face(needle_lower, part.trim()))
        .max()
}

fn score_single_face(needle_lower: &str, clean: &str) -> Option<i32> {
    if !clean.starts_with(needle_lower) {
        return None;
    }
    let rest = clean[needle_lower.len()..].trim();
    if !rest.is_empty() && !clean[needle_lower.len()..].starts_with([' ', '-']) {
        return None;
    }
    let mut score = if rest.is_empty() || rest == "regular" || rest == "normal" {
        100
    } else if rest.contains("regular") || rest.contains("normal") {
        70
    } else {
        40
    };
    const PENALTIES: [&str; 12] = [
        "bold", "italic", "oblique", "light", "thin", "hairline", "medium", "black", "heavy",
        "semi", "demi", "mono",
    ];
    for kw in PENALTIES {
        if rest.contains(kw) {
            score -= 30;
        }
    }
    Some(score)
}
