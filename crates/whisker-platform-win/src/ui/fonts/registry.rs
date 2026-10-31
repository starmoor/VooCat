//! Windows 字体注册表扫描、系统字体目录规范化校验与族名匹配打分辅助。

use std::{
    collections::HashMap,
    env,
    ffi::OsString,
    fs,
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
};

use windows::Win32::Foundation::{ERROR_MORE_DATA, HWND, LPARAM};
use windows::Win32::Graphics::Gdi::{
    DEFAULT_CHARSET, EnumFontFamiliesExW, GetDC, LOGFONTW, ReleaseDC, TEXTMETRICW,
};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, REG_EXPAND_SZ, REG_SZ, REG_VALUE_TYPE,
    RegCloseKey, RegEnumValueW, RegOpenKeyExW,
};
use windows::Win32::System::SystemInformation::GetSystemWindowsDirectoryW;
use windows::core::{PCWSTR, PWSTR, w};

const FONTS_REG_KEY: PCWSTR = w!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\Fonts");

/// 注册表中解析出的单条字体文件记录。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct RegFont {
    pub(super) name: String,
    pub(super) path: PathBuf,
    /// `true` 表示来自只读系统级 `HKLM`，`false` 表示来自用户级 `HKCU`。
    pub(super) from_hklm: bool,
}

pub(super) fn is_supported_font_ext(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        e.eq_ignore_ascii_case("ttf")
            || e.eq_ignore_ascii_case("otf")
            || e.eq_ignore_ascii_case("ttc")
    })
}

fn system_fonts_dir() -> PathBuf {
    let mut buf = vec![0u16; 260];
    // SAFETY: `buf` 为可写 UTF-16 切片，`GetSystemWindowsDirectoryW` 不会越界。
    let mut len = unsafe { GetSystemWindowsDirectoryW(Some(&mut buf)) } as usize;
    if len >= buf.len() {
        buf.resize(len + 1, 0);
        // SAFETY: 已按返回长度扩容至至少 `len + 1`，预留终止 NUL 空间。
        len = unsafe { GetSystemWindowsDirectoryW(Some(&mut buf)) } as usize;
    }
    if len > 0 && len < buf.len() {
        return PathBuf::from(OsString::from_wide(&buf[..len])).join("Fonts");
    }
    PathBuf::from(r"C:\Windows\Fonts")
}

/// 校验路径规范化后是否严格位于只读系统字体目录（`%WINDIR%\Fonts`）内，
/// 通过时直接返回 `fs::canonicalize` 后的规范路径供 `Font::open` 打开，消除路径竞态窗口。
pub(super) fn canonical_system_font_path(path: &Path) -> Option<PathBuf> {
    let file = fs::canonicalize(path).ok()?;
    let dir = fs::canonicalize(system_fonts_dir()).ok()?;
    let mut fc = file.components();
    let under_dir = dir.components().all(|dc| {
        fc.next().is_some_and(|c| {
            c.as_os_str()
                .to_string_lossy()
                .eq_ignore_ascii_case(&dc.as_os_str().to_string_lossy())
        })
    }) && fc.next().is_some();
    under_dir.then_some(file)
}

pub(super) fn read_registry_fonts() -> Vec<RegFont> {
    let win_fonts = system_fonts_dir();
    let mut out = Vec::new();
    for (root, from_hklm) in [(HKEY_CURRENT_USER, false), (HKEY_LOCAL_MACHINE, true)] {
        read_registry_fonts_from(root, from_hklm, &win_fonts, &mut out);
    }
    out
}

fn read_registry_fonts_from(root: HKEY, from_hklm: bool, base_dir: &Path, out: &mut Vec<RegFont>) {
    let mut hkey = HKEY::default();
    // SAFETY: 仅以只读权限枚举字体注册表键，并在循环结束后成对关闭句柄。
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
            out.push(RegFont {
                name,
                path: full,
                from_hklm,
            });
        }
    }
    unsafe {
        let _ = RegCloseKey(hkey);
    }
}

/// 按目标字重（300..=700）在注册表字体中匹配最接近的文件。
/// 返回 `(路径, 是否来自 HKLM, 是否命中真实目标字重)`。
pub(super) fn match_registry_font_for_weight(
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

fn score_font_name_for_weight(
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

pub(super) fn custom_font_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut push_dir = |dir: PathBuf| {
        let key = fs::canonicalize(&dir)
            .unwrap_or_else(|_| dir.clone())
            .to_string_lossy()
            .to_ascii_lowercase();
        if seen.insert(key) {
            dirs.push(dir);
        }
    };
    if let Ok(app_dirs) = whisker_core::paths::AppDirs::detect() {
        push_dir(app_dirs.home.join("fonts"));
    }
    if let Ok(exe) = env::current_exe()
        && let Some(parent) = exe.parent()
    {
        push_dir(parent.join("fonts"));
    }
    dirs
}

pub(super) const PINGFANG_DEFAULT_WEIGHT: u16 = 500;

/// 判断字体候选项是否为苹方（PingFang / 苹方），用于默认启用原生 500 字重。
pub(super) fn is_pingfang_choice(key: &str, label: &str) -> bool {
    let k = key.to_ascii_lowercase();
    let l = label.to_ascii_lowercase();
    k.contains("pingfang") || l.contains("pingfang") || label.contains("苹方")
}

pub(super) fn synthetic_embolden(weight: u16, exact_matched: bool) -> f32 {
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

/// 枚举当前 GDI 可见字体族名，键为 ASCII 小写名，值为原始族名。
pub(super) fn enum_installed_families() -> HashMap<String, String> {
    let mut out: HashMap<String, String> = HashMap::new();
    // SAFETY: `GetDC(None)` 返回屏幕 DC，回调仅同步写入栈上 `out`，随后成对 `ReleaseDC`。
    unsafe {
        let hdc = GetDC(Some(HWND::default()));
        if !hdc.is_invalid() {
            let lf = LOGFONTW {
                lfCharSet: DEFAULT_CHARSET,
                ..Default::default()
            };
            let ptr = (&mut out as *mut HashMap<String, String>) as isize;
            let _ = EnumFontFamiliesExW(hdc, &lf, Some(enum_font_cb), LPARAM(ptr), 0);
            let _ = ReleaseDC(Some(HWND::default()), hdc);
        }
    }
    out
}

pub(super) fn resolve_gdi_face(installed: &HashMap<String, String>, face: &str) -> Option<String> {
    let key = face.to_ascii_lowercase();
    if let Some(exact) = installed.get(&key) {
        return Some(exact.clone());
    }
    let trimmed = key.trim_start_matches('.');
    if trimmed != key
        && let Some(exact) = installed.get(trimmed)
    {
        return Some(exact.clone());
    }
    installed
        .iter()
        .find(|(k, _)| k.starts_with(&key) || k.trim_start_matches('.') == trimmed)
        .map(|(_, v)| v.clone())
}

unsafe extern "system" fn enum_font_cb(
    lpelfe: *const LOGFONTW,
    _lpntme: *const TEXTMETRICW,
    _font_type: u32,
    lparam: LPARAM,
) -> i32 {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if lpelfe.is_null() || lparam.0 == 0 {
            return 1;
        }
        // SAFETY: `EnumFontFamiliesExW` 保证 `lpelfe` 有效，且 `lparam` 指向同步调用栈上的 `HashMap`。
        let lf = unsafe { &*lpelfe };
        // SAFETY: 回调期间独占访问调用栈上的 `HashMap`。
        let out = unsafe { &mut *(lparam.0 as *mut HashMap<String, String>) };
        let len = lf
            .lfFaceName
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(lf.lfFaceName.len());
        let name = String::from_utf16_lossy(&lf.lfFaceName[..len]);
        if !name.is_empty() && !name.starts_with('@') {
            out.entry(name.to_ascii_lowercase()).or_insert(name);
        }
        1
    }))
    .unwrap_or(0)
}

/// 从 `AddFontResourceExW` 新增的 GDI 族名里挑出最适合的简体/主族名（用于中文系统本地化名称兜底）。
pub(super) fn pick_newly_registered_face(
    before: &HashMap<String, String>,
    after: &HashMap<String, String>,
) -> Option<String> {
    after
        .iter()
        .filter(|(k, _)| !before.contains_key(*k))
        .max_by_key(|(low, raw)| {
            let mut score = 0i32;
            if raw.starts_with('.') {
                score -= 200;
            }
            if low.contains(" sc") || raw.ends_with("-简") || raw.contains("简体") {
                score += 100;
            }
            if raw.ends_with("-繁") || low.contains(" tc") || low.contains(" hk") {
                score -= 60;
            }
            (score, std::cmp::Reverse(raw.len()))
        })
        .map(|(_, raw)| raw.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn score_prefers_requested_weight_and_matches_ttc_compound() {
        let regular =
            score_font_name_for_weight("noto sans sc", "Noto Sans SC Regular (TrueType)", 400)
                .unwrap();
        let bold_for_reg =
            score_font_name_for_weight("noto sans sc", "Noto Sans SC Bold (TrueType)", 400)
                .unwrap();
        let bold_for_bold =
            score_font_name_for_weight("noto sans sc", "Noto Sans SC Bold (TrueType)", 700)
                .unwrap();
        let reg_for_bold =
            score_font_name_for_weight("noto sans sc", "Noto Sans SC Regular (TrueType)", 700)
                .unwrap();
        assert!(regular.0 > bold_for_reg.0 && regular.1);
        assert!(bold_for_bold.0 > reg_for_bold.0 && bold_for_bold.1 && !reg_for_bold.1);

        let msyh_light = score_font_name_for_weight(
            "microsoft yahei ui",
            "Microsoft YaHei Light & Microsoft YaHei UI Light (TrueType)",
            300,
        )
        .unwrap();
        let msyh_bold = score_font_name_for_weight(
            "microsoft yahei ui",
            "Microsoft YaHei Bold & Microsoft YaHei UI Bold (TrueType)",
            700,
        )
        .unwrap();
        assert_eq!(msyh_light, (100, true));
        assert_eq!(msyh_bold, (100, true));

        let deng_bold =
            score_font_name_for_weight("dengxian", "DengXian Bold (TrueType)", 700).unwrap();
        assert_eq!(deng_bold, (100, true));

        assert!(
            score_font_name_for_weight("noto sans sc", "Noto Sans SCExtra (TrueType)", 400)
                .is_none()
        );
    }

    #[test]
    fn supported_ext_filters_non_fonts() {
        assert!(is_supported_font_ext(Path::new("MiSans.TTF")));
        assert!(is_supported_font_ext(Path::new("NotoSansCJK.ttc")));
        assert!(is_supported_font_ext(Path::new("IBMPlex.otf")));
        assert!(!is_supported_font_ext(Path::new("readme.txt")));
    }

    #[test]
    fn pick_newly_registered_face_prefers_sc_over_tc_and_dot_names() {
        let mut before = std::collections::HashMap::new();
        before.insert("microsoft yahei ui".into(), "Microsoft YaHei UI".into());
        let mut after = before.clone();
        after.insert(".sf ns".into(), ".SF NS".into());
        after.insert("苹方-繁".into(), "苹方-繁".into());
        after.insert("苹方-简".into(), "苹方-简".into());
        assert_eq!(
            pick_newly_registered_face(&before, &after).as_deref(),
            Some("苹方-简")
        );
    }
}
