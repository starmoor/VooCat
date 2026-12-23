//! 设置面板的数据目录打开与系统文件夹选择对话框操作。

use std::path::Path;

use windows::Win32::Graphics::Gdi::InvalidateRect;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoCreateInstance,
    CoInitializeEx, CoTaskMemFree, CoUninitialize,
};
use windows::Win32::UI::Shell::{
    FOS_FORCEFILESYSTEM, FOS_PATHMUSTEXIST, FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog,
    IShellItem, SHCreateItemFromParsingName, SIGDN_FILESYSPATH, ShellExecuteW,
};
use windows::core::w;

use super::super::*;

struct ComGuard;

impl Drop for ComGuard {
    fn drop(&mut self) {
        // SAFETY: 仅在对应 CoInitializeEx 返回成功时构造，且晚于全部 COM 接口析构。
        unsafe { CoUninitialize() };
    }
}

pub(super) unsafe fn handle_open_data_dir(hwnd: HWND) {
    let Some(dir) = with_active(|s| s.current_data_dir.clone()) else {
        return;
    };
    if dir.trim().is_empty() || !Path::new(&dir).is_dir() {
        return;
    }
    let wide = to_wide(&dir);
    // SAFETY: ACTIVE 借用已释放，路径已确认是本地已存在目录。
    unsafe {
        let _ = ShellExecuteW(
            Some(hwnd),
            w!("explore"),
            PCWSTR(wide.as_ptr()),
            None,
            None,
            SW_SHOWNORMAL,
        );
    }
}

unsafe fn pick_folder(owner: HWND, initial: &str) -> Option<String> {
    // SAFETY: 先初始化单线程套间并用 ComGuard 兜底，随后创建/调用的文件对话框接口都在 _com 之前释放。
    unsafe {
        if CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).is_err() {
            return None;
        }
        let _com = ComGuard;
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let opts = dialog.GetOptions().ok()?;
        dialog
            .SetOptions(opts | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST)
            .ok()?;
        let title = to_wide("选择 VooCat 数据目录");
        let _ = dialog.SetTitle(PCWSTR(title.as_ptr()));
        if !initial.trim().is_empty() && Path::new(initial).is_dir() {
            let wide = to_wide(initial);
            if let Ok(folder) =
                SHCreateItemFromParsingName::<_, _, IShellItem>(PCWSTR(wide.as_ptr()), None)
            {
                let _ = dialog.SetFolder(&folder);
            }
        }
        dialog.Show(Some(owner)).ok()?;
        let item = dialog.GetResult().ok()?;
        let raw = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let text = raw.to_string().ok();
        CoTaskMemFree(Some(raw.0.cast()));
        text.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
    }
}

pub(super) unsafe fn handle_change_data_dir(hwnd: HWND) {
    let Some(initial) = with_active(|s| {
        if s.data_dir_overridden || !s.data_dir_writable {
            return None;
        }
        Some(
            s.pending_data_dir
                .as_deref()
                .or(s.initial_pending_data_dir.as_deref())
                .filter(|p| Path::new(p).is_dir())
                .unwrap_or(&s.current_data_dir)
                .to_string(),
        )
    })
    .flatten() else {
        return;
    };
    // 必须在释放 ACTIVE 借用后打开系统模态文件夹选择器，避免重入消息借用冲突。
    let Some(picked) = (unsafe { pick_folder(hwnd, &initial) }) else {
        return;
    };
    let hint = with_active(|s| {
        let baseline = s
            .initial_pending_data_dir
            .as_deref()
            .unwrap_or(&s.current_data_dir);
        if same_data_dir(&picked, baseline) {
            s.pending_data_dir = None;
            if let Some(prev) = &s.initial_pending_data_dir {
                format!("新目录已保存，下次重启生效：{prev}")
            } else {
                "修改后下次重启生效；如要保留旧数据请退出后手动复制".to_string()
            }
        } else {
            s.pending_data_dir = Some(picked.clone());
            format!("已选择新目录，点保存后于下次重启生效：{picked}")
        }
    });
    if let Some(text) = hint
        && let Some(ctrl) = unsafe { crate::settings_dialog::get_ctrl(hwnd, ID_DATA_DIR_HINT) }
    {
        let w = to_wide(&text);
        unsafe {
            let _ = SetWindowTextW(ctrl, PCWSTR(w.as_ptr()));
            let _ = InvalidateRect(Some(ctrl), None, true);
        }
    }
}
