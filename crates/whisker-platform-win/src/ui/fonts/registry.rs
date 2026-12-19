//! Windows 字体注册表扫描与系统字体目录规范化校验。
//! 子模块导航：GDI 字体枚举 `gdi`、字重匹配打分与加粗强度 `matching`。

use std::{
    env,
    ffi::OsString,
    fs,
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
};

use windows::Win32::Foundation::ERROR_MORE_DATA;
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, REG_EXPAND_SZ, REG_SZ, REG_VALUE_TYPE,
    RegCloseKey, RegEnumValueW, RegOpenKeyExW,
};
use windows::Win32::System::SystemInformation::GetSystemWindowsDirectoryW;
use windows::core::{PCWSTR, PWSTR, w};

mod gdi;
mod matching;
pub(super) use gdi::{enum_installed_families, pick_newly_registered_face, resolve_gdi_face};
#[cfg(test)]
use matching::score_font_name_for_weight;
pub(super) use matching::{
    PINGFANG_DEFAULT_WEIGHT, is_pingfang_choice, match_registry_font_for_weight, synthetic_embolden,
};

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

#[cfg(test)]
mod tests;
