//! Windows 字体注册表扫描、系统字体目录规范化校验与族名匹配打分辅助。

use std::{
    env, fs,
    path::{Path, PathBuf},
};

use windows::Win32::Foundation::ERROR_MORE_DATA;
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, REG_EXPAND_SZ, REG_SZ, REG_VALUE_TYPE,
    RegCloseKey, RegEnumValueW, RegOpenKeyExW,
};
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
    env::var_os("WINDIR")
        .filter(|v| !v.is_empty())
        .map(|v| PathBuf::from(v).join("Fonts"))
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows\Fonts"))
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

pub(super) fn match_registry_font(family: &str, entries: &[RegFont]) -> Option<(PathBuf, bool)> {
    let needle = family.to_ascii_lowercase();
    let mut best: Option<(i32, &RegFont)> = None;
    for entry in entries {
        let Some(score) = score_font_name(&needle, &entry.name) else {
            continue;
        };
        if !entry.path.is_file() {
            continue;
        }
        if best.is_none_or(|(bs, _)| score > bs) {
            best = Some((score, entry));
        }
    }
    best.map(|(_, e)| (e.path.clone(), e.from_hklm))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn score_prefers_regular_over_bold_and_matches_ttc_compound() {
        let regular = score_font_name("noto sans sc", "Noto Sans SC Regular (TrueType)").unwrap();
        let bold = score_font_name("noto sans sc", "Noto Sans SC Bold (TrueType)").unwrap();
        let ttc =
            score_font_name("noto sans sc", "Noto Sans JP & Noto Sans SC (TrueType)").unwrap();
        assert!(regular > bold);
        assert_eq!(ttc, 100);
        assert!(score_font_name("noto sans sc", "Noto Sans SCExtra (TrueType)").is_none());
    }

    #[test]
    fn supported_ext_filters_non_fonts() {
        assert!(is_supported_font_ext(Path::new("MiSans.TTF")));
        assert!(is_supported_font_ext(Path::new("NotoSansCJK.ttc")));
        assert!(is_supported_font_ext(Path::new("IBMPlex.otf")));
        assert!(!is_supported_font_ext(Path::new("readme.txt")));
    }
}
