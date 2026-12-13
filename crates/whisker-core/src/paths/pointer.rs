//! 数据目录指针文件 `data-dir.txt` 解析、旧默认路径计算与目录可写性探测。

use std::{
    ffi::OsString,
    fs,
    io::{self, Read as _},
    path::{Path, PathBuf},
};

use super::{MAX_POINTER_BYTES, PointerRead};

pub(super) fn non_blank_os(v: OsString) -> Option<OsString> {
    match v.to_str() {
        Some(s) => {
            let trimmed = s.trim();
            (!trimmed.is_empty()).then(|| OsString::from(trimmed))
        }
        None => (!v.is_empty()).then_some(v),
    }
}

pub(super) fn windows_ambiguous_path_reason(trimmed: &str) -> Option<&'static str> {
    let bytes = trimmed.as_bytes();
    if bytes.len() >= 2
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && !matches!(bytes.get(2), Some(b'\\' | b'/'))
    {
        return Some("不支持 Windows 盘符相对路径（如 C:foo），请填写完整路径");
    }
    if trimmed.starts_with('\\') && !trimmed.starts_with("\\\\") {
        return Some("不支持缺少盘符的 Windows 根路径（如 \\foo），请填写完整路径");
    }
    None
}

/// 按旧版约定计算用户默认目录：`<APPDATA>/VooCat` 或 `<HOME>/.voocat`。
pub fn legacy_home(appdata: Option<OsString>, home: Option<OsString>) -> Option<PathBuf> {
    if let Some(p) = appdata.and_then(non_blank_os) {
        return Some(PathBuf::from(p).join("VooCat"));
    }
    home.and_then(non_blank_os)
        .map(|p| PathBuf::from(p).join(".voocat"))
}

/// 解析指针文件文本（单行 UTF-8，忽略首尾空白与 BOM；相对路径相对 `exe_dir`）。
pub fn parse_pointer_text(raw: &str, exe_dir: &Path) -> Result<Option<PathBuf>, String> {
    let trimmed = raw.trim_start_matches('\u{feff}').trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if trimmed.len() > MAX_POINTER_BYTES {
        return Err(format!("路径长度超过 {MAX_POINTER_BYTES} 字节"));
    }
    if trimmed.chars().any(char::is_control) {
        return Err("仅支持单行路径且不能包含控制字符".to_string());
    }
    if let Some(reason) = windows_ambiguous_path_reason(trimmed) {
        return Err(reason.to_string());
    }
    let path = PathBuf::from(trimmed);
    #[cfg(windows)]
    {
        let has_prefix = path
            .components()
            .any(|c| matches!(c, std::path::Component::Prefix(_)));
        if path.has_root() && !path.is_absolute() {
            return Err("不支持缺少盘符的 Windows 根路径，请填写完整路径".to_string());
        }
        if has_prefix && !path.has_root() {
            return Err("不支持 Windows 盘符相对路径，请填写完整路径".to_string());
        }
    }
    if path.is_absolute() {
        Ok(Some(path))
    } else {
        Ok(Some(exe_dir.join(path)))
    }
}

/// 有界读取并解析 `<exe_dir>/data-dir.txt`。
pub fn read_pointer_file(path: &Path, exe_dir: &Path) -> PointerRead {
    let file = match fs::File::open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return PointerRead::Missing,
        Err(e) => return PointerRead::Invalid(format!("读取失败：{e}")),
    };
    let mut buf = Vec::new();
    if let Err(e) = file
        .take((MAX_POINTER_BYTES + 1) as u64)
        .read_to_end(&mut buf)
    {
        return PointerRead::Invalid(format!("读取失败：{e}"));
    }
    if buf.len() > MAX_POINTER_BYTES {
        return PointerRead::Invalid(format!("文件超过 {MAX_POINTER_BYTES} 字节上限"));
    }
    let text = match String::from_utf8(buf) {
        Ok(s) => s,
        Err(_) => return PointerRead::Invalid("不是合法的 UTF-8 文本".to_string()),
    };
    match parse_pointer_text(&text, exe_dir) {
        Ok(None) => PointerRead::Empty,
        Ok(Some(p)) => PointerRead::Valid(p),
        Err(msg) => PointerRead::Invalid(msg),
    }
}

/// 检查目录本身是否可写，或（尚不存在时）其最近已存在的祖先目录是否可写；遇到普通文件返回 `false`。
pub fn can_use_dir_with(dir: &Path, can_write: impl Fn(&Path) -> bool) -> bool {
    let mut cur = Some(dir);
    while let Some(p) = cur {
        if p.as_os_str().is_empty() {
            return false;
        }
        match fs::metadata(p) {
            Ok(meta) if meta.is_dir() => return can_write(p),
            Ok(_) => return false,
            Err(e) if e.kind() == io::ErrorKind::NotFound => cur = p.parent(),
            Err(_) => return false,
        }
    }
    false
}
