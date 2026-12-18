//! 设置面板右栏「Mod 管理」卡片：列表展示、启停、重载、安全卸载与 `.zip` 导入（后台线程异步执行）。

use std::{
    path::Path,
    sync::{Mutex, atomic::Ordering},
    thread,
};

use whisker_platform::settings::{
    ModAction, ModActionOutcome, ModEntryView, format_mod_row, mod_handler,
};
use whisker_render::ui::controls::ButtonKind;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Gdi::InvalidateRect;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoCreateInstance,
    CoInitializeEx, CoTaskMemFree, CoUninitialize,
};
use windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
use windows::Win32::UI::Shell::{
    FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FOS_PATHMUSTEXIST, FileOpenDialog, IFileOpenDialog,
    SIGDN_FILESYSPATH,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetDlgItem, IDYES, MB_DEFBUTTON2, MB_ICONQUESTION, MB_ICONWARNING, MB_OK, MB_YESNO,
    MessageBoxW, PostMessageW, SendMessageW, SetWindowTextW,
};
use windows::core::{PCWSTR, w};

use crate::{to_wide, ui::SurfaceRole};

use super::super::controls::{Builder, R_MOD_LIST, SS_NOPREFIX_VAL, br};
use super::super::{
    ID_MOD_HINT, ID_MOD_IMPORT, ID_MOD_LIST, ID_MOD_RELOAD, ID_MOD_TOGGLE, ID_MOD_UNINSTALL,
    ID_SEC_MODS, LB_ADDSTRING_MSG, LB_GETCURSEL_MSG, LB_SETCURSEL_MSG, SETTINGS_HWND, WM_MODS_DONE,
    with_active,
};

const LB_RESETCONTENT_MSG: u32 = 0x0184;

struct ModJobResult {
    session_id: u64,
    seq: u64,
    outcome: Result<ModActionOutcome, String>,
}

static LATEST_MOD_RESULT: Mutex<Option<ModJobResult>> = Mutex::new(None);

/// 清空跨线程 Mod 操作回传槽，防止上一轮设置面板的迟到结果串入新会话。
pub(in crate::settings_dialog) fn clear_results() {
    if let Ok(mut guard) = LATEST_MOD_RESULT.lock() {
        *guard = None;
    }
}

struct ComGuard;

impl Drop for ComGuard {
    fn drop(&mut self) {
        // SAFETY: 仅在对应 CoInitializeEx 返回成功时构造，且晚于全部 COM 接口析构。
        unsafe { CoUninitialize() };
    }
}

/// 构建右栏上方「Mod 管理」卡片的列表、状态提示与操作按钮。
pub(in crate::settings_dialog) unsafe fn populate_mods_card(b: &Builder) {
    let entries = with_active(|s| s.mods.clone()).unwrap_or_default();
    let count = entries.len();
    unsafe {
        b.label(ID_SEC_MODS, "Mod 管理", br(554, 10, 160, 18), true);
        let list = b.listbox(ID_MOD_LIST, R_MOD_LIST);
        fill_listbox(list, &entries, None);
        b.label_with(
            ID_MOD_HINT,
            "",
            br(562, 360, 332, 36),
            b.fonts.caption,
            SS_NOPREFIX_VAL,
        );
        let _ = b.button(
            ID_MOD_TOGGLE,
            "禁用",
            br(562, 402, 82, 28),
            ButtonKind::Secondary,
            SurfaceRole::Card,
        );
        let _ = b.button(
            ID_MOD_RELOAD,
            "重载",
            br(650, 402, 68, 28),
            ButtonKind::Secondary,
            SurfaceRole::Card,
        );
        let _ = b.button(
            ID_MOD_IMPORT,
            "导入 .zip…",
            br(724, 402, 90, 28),
            ButtonKind::Secondary,
            SurfaceRole::Card,
        );
        let _ = b.button(
            ID_MOD_UNINSTALL,
            "卸载",
            br(820, 402, 74, 28),
            ButtonKind::Destructive,
            SurfaceRole::Card,
        );
        sync_buttons(b.hwnd);
        let default_hint = if count == 0 {
            "暂无已加载的 Mod，可点击「导入 .zip…」添加。".to_string()
        } else {
            entries
                .first()
                .map(entry_hint)
                .unwrap_or_else(|| format!("共 {count} 个 Mod（改动在关闭设置后生效）"))
        };
        set_hint(b.hwnd, &default_hint);
    }
}

fn entry_hint(entry: &ModEntryView) -> String {
    if let Some(err) = &entry.error {
        format!("异常：{err}")
    } else if entry.bundled {
        format!(
            "{}：{} · {}（内置 Mod 仅支持启停，不可卸载）",
            entry.id,
            entry.source_label(),
            entry.status_label()
        )
    } else {
        format!(
            "{}：{} · {}（改动在关闭设置后同步生效）",
            entry.id,
            entry.source_label(),
            entry.status_label()
        )
    }
}

unsafe fn fill_listbox(list: HWND, entries: &[ModEntryView], keep_id: Option<&str>) {
    unsafe {
        SendMessageW(list, LB_RESETCONTENT_MSG, None, None);
        for entry in entries {
            let row = format_mod_row(entry);
            let wide = to_wide(&row);
            SendMessageW(
                list,
                LB_ADDSTRING_MSG,
                None,
                Some(LPARAM(wide.as_ptr() as isize)),
            );
        }
        if !entries.is_empty() {
            let idx = keep_id
                .and_then(|id| entries.iter().position(|e| e.id == id))
                .unwrap_or(0);
            SendMessageW(list, LB_SETCURSEL_MSG, Some(WPARAM(idx)), None);
        }
    }
}

unsafe fn set_hint(hwnd: HWND, text: &str) {
    if let Ok(ctrl) = unsafe { GetDlgItem(Some(hwnd), ID_MOD_HINT) } {
        let wide = to_wide(text);
        unsafe {
            let _ = SetWindowTextW(ctrl, PCWSTR(wide.as_ptr()));
            let _ = InvalidateRect(Some(ctrl), None, true);
        }
    }
}

unsafe fn set_btn_enabled(hwnd: HWND, id: i32, enabled: bool) {
    if let Ok(btn) = unsafe { GetDlgItem(Some(hwnd), id) } {
        unsafe {
            let _ = EnableWindow(btn, enabled);
            let _ = InvalidateRect(Some(btn), None, false);
        }
    }
}

unsafe fn selected_entry(hwnd: HWND) -> Option<ModEntryView> {
    let list = unsafe { GetDlgItem(Some(hwnd), ID_MOD_LIST) }.ok()?;
    let sel = unsafe { SendMessageW(list, LB_GETCURSEL_MSG, None, None).0 };
    if sel < 0 {
        return None;
    }
    with_active(|s| s.mods.get(sel as usize).cloned()).flatten()
}

unsafe fn sync_buttons(hwnd: HWND) {
    let busy = with_active(|s| s.mod_busy).unwrap_or(false);
    let selected = unsafe { selected_entry(hwnd) };
    let has_handler = mod_handler().is_some();
    if let Ok(toggle_btn) = unsafe { GetDlgItem(Some(hwnd), ID_MOD_TOGGLE) } {
        let label = match &selected {
            Some(entry) if entry.enabled || entry.error.is_some() => "禁用",
            Some(_) => "启用",
            None => "启用/禁用",
        };
        let wide = to_wide(label);
        unsafe {
            let _ = SetWindowTextW(toggle_btn, PCWSTR(wide.as_ptr()));
            let _ = EnableWindow(toggle_btn, !busy && has_handler && selected.is_some());
            let _ = InvalidateRect(Some(toggle_btn), None, false);
        }
    }
    unsafe {
        set_btn_enabled(hwnd, ID_MOD_RELOAD, !busy && has_handler);
        set_btn_enabled(hwnd, ID_MOD_IMPORT, !busy && has_handler);
        let can_uninstall =
            !busy && has_handler && selected.as_ref().is_some_and(|entry| !entry.bundled);
        set_btn_enabled(hwnd, ID_MOD_UNINSTALL, can_uninstall);
    }
}

/// 列表选中项变化时同步按钮启用态与下方提示。
pub(super) unsafe fn sync_selection(hwnd: HWND) {
    unsafe { sync_buttons(hwnd) };
    if let Some(entry) = unsafe { selected_entry(hwnd) } {
        unsafe { set_hint(hwnd, &entry_hint(&entry)) };
    }
}

unsafe fn start_action(
    hwnd: HWND,
    action: ModAction,
    busy_text: &str,
    pending_import: Option<String>,
) {
    let Some(handler) = mod_handler() else {
        unsafe { set_hint(hwnd, "当前运行时不支持在面板内管理 Mod") };
        return;
    };
    let started = with_active(|s| {
        if s.mod_busy {
            return None;
        }
        s.mod_busy = true;
        s.mod_seq = s.mod_seq.wrapping_add(1).max(1);
        s.pending_import_zip = pending_import;
        Some((s.session_id, s.mod_seq))
    })
    .flatten();
    let Some((session_id, seq)) = started else {
        return;
    };
    unsafe {
        set_hint(hwnd, busy_text);
        sync_buttons(hwnd);
    }
    let target_raw = hwnd.0 as isize;
    let spawn_res = thread::Builder::new()
        .name("voocat-settings-mods".into())
        .spawn(move || {
            let outcome = handler(action);
            if SETTINGS_HWND.load(Ordering::Acquire) != target_raw {
                return;
            }
            if let Ok(mut guard) = LATEST_MOD_RESULT.lock() {
                let newer = guard
                    .as_ref()
                    .is_none_or(|prev| (session_id, seq) >= (prev.session_id, prev.seq));
                if newer {
                    *guard = Some(ModJobResult {
                        session_id,
                        seq,
                        outcome,
                    });
                }
            }
            if SETTINGS_HWND.load(Ordering::Acquire) == target_raw {
                let target = HWND(target_raw as *mut core::ffi::c_void);
                // SAFETY: 仅投递无负载通知消息唤醒设置面板读取 `LATEST_MOD_RESULT`。
                unsafe {
                    let _ = PostMessageW(Some(target), WM_MODS_DONE, WPARAM(0), LPARAM(0));
                }
            }
        });
    if spawn_res.is_err() {
        let _ = with_active(|s| {
            if s.session_id == session_id && s.mod_seq == seq {
                s.mod_busy = false;
                s.pending_import_zip = None;
            }
        });
        unsafe {
            set_hint(hwnd, "启动后台线程失败，请稍后重试");
            sync_buttons(hwnd);
        }
    }
}

pub(super) unsafe fn handle_toggle(hwnd: HWND) {
    let Some(entry) = (unsafe { selected_entry(hwnd) }) else {
        return;
    };
    let disabled = entry.enabled || entry.error.is_some();
    let busy = if disabled {
        format!("正在禁用 {}…", entry.id)
    } else {
        format!("正在启用并校验 {}…", entry.id)
    };
    unsafe {
        start_action(
            hwnd,
            ModAction::SetDisabled {
                id: entry.id,
                disabled,
            },
            &busy,
            None,
        );
    }
}

pub(super) unsafe fn handle_reload(hwnd: HWND) {
    unsafe { start_action(hwnd, ModAction::Reload, "正在重载并校验全部 Mod…", None) };
}

pub(super) unsafe fn handle_uninstall(hwnd: HWND) {
    let Some(entry) = (unsafe { selected_entry(hwnd) }) else {
        return;
    };
    if entry.bundled {
        unsafe { set_hint(hwnd, "内置 Mod 不允许卸载，可选择禁用") };
        return;
    }
    let prompt = format!(
        "确定卸载外部 Mod「{}」吗？\n\n将永久删除 mods/{} 目录并清理关联记录，此操作不可恢复。",
        entry.id, entry.id
    );
    let (msg_w, title_w) = (to_wide(&prompt), to_wide("确认卸载 Mod"));
    // SAFETY: 弹窗前未持有 ACTIVE 借用，避免重入消息借用冲突。
    let choice = unsafe {
        MessageBoxW(
            Some(hwnd),
            PCWSTR(msg_w.as_ptr()),
            PCWSTR(title_w.as_ptr()),
            MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2,
        )
    };
    if choice != IDYES {
        return;
    }
    let busy = format!("正在卸载 {}…", entry.id);
    unsafe { start_action(hwnd, ModAction::Uninstall { id: entry.id }, &busy, None) };
}

unsafe fn pick_zip_file(owner: HWND) -> Option<String> {
    // SAFETY: 初始化单线程套间并用 ComGuard 兜底，COM 接口均在 _com 之前释放。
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
        let title = to_wide("选择 Mod 压缩包（.zip）");
        let _ = dialog.SetTitle(PCWSTR(title.as_ptr()));
        let _ = dialog.SetDefaultExtension(w!("zip"));
        dialog.Show(Some(owner)).ok()?;
        let item = dialog.GetResult().ok()?;
        let raw = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let text = raw.to_string().ok();
        CoTaskMemFree(Some(raw.0.cast()));
        text.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
    }
}

pub(super) unsafe fn handle_import(hwnd: HWND) {
    if with_active(|s| s.mod_busy).unwrap_or(true) {
        return;
    }
    // SAFETY: 未持有 ACTIVE 借用，模态文件选择框可安全重入消息循环。
    let Some(picked) = (unsafe { pick_zip_file(hwnd) }) else {
        return;
    };
    let is_zip = Path::new(&picked)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("zip"));
    if !is_zip {
        let (m, t) = (
            to_wide("请选择 .zip 格式的 Mod 压缩包。"),
            to_wide("无法导入"),
        );
        unsafe {
            MessageBoxW(
                Some(hwnd),
                PCWSTR(m.as_ptr()),
                PCWSTR(t.as_ptr()),
                MB_OK | MB_ICONWARNING,
            );
        }
        return;
    }
    unsafe {
        start_action(
            hwnd,
            ModAction::Import {
                zip_path: picked.clone(),
                force: false,
            },
            "正在导入并校验 Mod 压缩包…",
            Some(picked),
        );
    }
}

pub(super) unsafe fn handle_mods_done(hwnd: HWND) {
    let Some(res) = LATEST_MOD_RESULT.lock().ok().and_then(|mut g| g.take()) else {
        return;
    };
    let keep_id = unsafe { selected_entry(hwnd) }.map(|e| e.id);
    let applied = with_active(|s| {
        if s.session_id != res.session_id || s.mod_seq != res.seq {
            return None;
        }
        s.mod_busy = false;
        let pending_zip = s.pending_import_zip.take();
        match res.outcome {
            Ok(out) => {
                s.mods = out.mods.clone();
                let conflict_zip = if out.conflict { pending_zip } else { None };
                Some((Some(out.mods), out.message, conflict_zip))
            }
            Err(err) => Some((None, err, None)),
        }
    })
    .flatten();
    let Some((updated_mods, message, conflict_zip)) = applied else {
        return;
    };
    unsafe {
        if let Some(entries) = updated_mods
            && let Ok(list) = GetDlgItem(Some(hwnd), ID_MOD_LIST)
        {
            fill_listbox(list, &entries, keep_id.as_deref());
        }
        set_hint(hwnd, &message);
        sync_buttons(hwnd);
    }
    if let Some(zip_path) = conflict_zip {
        let prompt = format!("{message}\n\n是否覆盖现有版本？");
        let (msg_w, title_w) = (to_wide(&prompt), to_wide("同名 Mod 已存在"));
        let choice = unsafe {
            MessageBoxW(
                Some(hwnd),
                PCWSTR(msg_w.as_ptr()),
                PCWSTR(title_w.as_ptr()),
                MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2,
            )
        };
        if choice == IDYES {
            unsafe {
                start_action(
                    hwnd,
                    ModAction::Import {
                        zip_path,
                        force: true,
                    },
                    "正在覆盖导入并校验 Mod…",
                    None,
                );
            }
        }
    }
}
