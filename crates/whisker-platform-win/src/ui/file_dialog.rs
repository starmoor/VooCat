//! 原生 Win32 文件打开对话框（`IFileOpenDialog`）与扩展名校验辅助，供设置面板与调试窗口复用。

use std::path::Path;

use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoCreateInstance,
    CoInitializeEx, CoTaskMemFree, CoUninitialize,
};
use windows::Win32::UI::Shell::{
    FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FOS_PATHMUSTEXIST, FileOpenDialog, IFileOpenDialog,
    SIGDN_FILESYSPATH,
};
use windows::core::PCWSTR;

use crate::to_wide;

struct ComGuard;

impl Drop for ComGuard {
    fn drop(&mut self) {
        // SAFETY: 仅在对应 `CoInitializeEx` 返回成功（`S_OK` / `S_FALSE`）时构造，且晚于全部 COM 接口析构。
        unsafe { CoUninitialize() };
    }
}

/// 打开系统原生单文件选择框并返回选中的文件系统路径（取消或初始化失败返回 `None`）。
///
/// 当前根 `Cargo.toml` 未启用 `Win32_UI_Shell_Common`，不调用 `SetFileTypes`；
/// 调用方需在返回后配合 [`has_extension`] 校验扩展名。
pub(crate) unsafe fn pick_open_file(owner: HWND, title: &str, default_ext: &str) -> Option<String> {
    // SAFETY: 初始化单线程套间并用 `ComGuard` 兜底；COM 接口均在 `_com` 之后声明，按逆序先于 `CoUninitialize` 释放。
    unsafe {
        if CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).is_err() {
            return None;
        }
        let _com = ComGuard;
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let opts = dialog.GetOptions().ok()?;
        dialog
            .SetOptions(opts | FOS_FORCEFILESYSTEM | FOS_FILEMUSTEXIST | FOS_PATHMUSTEXIST)
            .ok()?;
        let title_w = to_wide(title);
        let _ = dialog.SetTitle(PCWSTR(title_w.as_ptr()));
        let ext_clean = default_ext.trim().trim_start_matches('.');
        if !ext_clean.is_empty() {
            let ext_w = to_wide(ext_clean);
            let _ = dialog.SetDefaultExtension(PCWSTR(ext_w.as_ptr()));
        }
        dialog.Show((!owner.is_invalid()).then_some(owner)).ok()?;
        let item = dialog.GetResult().ok()?;
        let raw = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let text = raw.to_string().ok();
        CoTaskMemFree(Some(raw.0.cast()));
        text.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
    }
}

/// 判断路径的文件扩展名是否与 `ext` 匹配（忽略首尾空白、前导 `.` 与 ASCII 大小写）。
pub(crate) fn has_extension(path: &str, ext: &str) -> bool {
    let want = ext.trim().trim_start_matches('.');
    if want.is_empty() {
        return false;
    }
    Path::new(path.trim())
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case(want))
}

#[cfg(test)]
mod tests {
    use super::has_extension;

    #[test]
    fn has_extension_matches_case_insensitively_and_rejects_invalid() {
        assert!(has_extension("pack.zip", "zip"));
        assert!(has_extension(r"C:\mods\PACK.ZIP", "zip"));
        assert!(has_extension("  demo.NDJSON  ", ".ndjson"));
        assert!(!has_extension("pack.tar.gz", "zip"));
        assert!(!has_extension("README", "zip"));
        assert!(!has_extension("pack.", "zip"));
        assert!(!has_extension("pack.zip", ""));
        assert!(!has_extension("pack.zip", "."));
    }
}
