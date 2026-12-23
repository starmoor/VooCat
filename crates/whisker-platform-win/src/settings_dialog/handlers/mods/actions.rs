//! 设置面板「Mod 管理」异步动作派发、确认弹窗与后台结果回填。

use std::{
    sync::{Mutex, atomic::Ordering},
    thread,
};

use whisker_platform::settings::{ModAction, ModActionOutcome, mod_handler};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    IDYES, MB_DEFBUTTON2, MB_ICONQUESTION, MB_ICONWARNING, MB_OK, MB_YESNO, MessageBoxW,
    PostMessageW,
};
use windows::core::PCWSTR;

use crate::{
    to_wide,
    ui::file_dialog::{has_extension, pick_open_file},
};

use super::super::super::{ID_MOD_LIST, SETTINGS_HWND, WM_MODS_DONE, with_active};
use super::{fill_listbox, selected_entry, set_hint, sync_buttons};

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

pub(in crate::settings_dialog::handlers) unsafe fn handle_toggle(hwnd: HWND) {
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

pub(in crate::settings_dialog::handlers) unsafe fn handle_reload(hwnd: HWND) {
    unsafe { start_action(hwnd, ModAction::Reload, "正在重载并校验全部 Mod…", None) };
}

pub(in crate::settings_dialog::handlers) unsafe fn handle_uninstall(hwnd: HWND) {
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

pub(in crate::settings_dialog::handlers) unsafe fn handle_import(hwnd: HWND) {
    if with_active(|s| s.mod_busy).unwrap_or(true) {
        return;
    }
    // SAFETY: 未持有 ACTIVE 借用，模态文件选择框可安全重入消息循环。
    let Some(picked) = (unsafe {
        pick_open_file(
            hwnd,
            "选择 Mod 压缩包（.zip）",
            "zip",
            &[("Mod 压缩包 (*.zip)", "*.zip"), ("所有文件 (*.*)", "*.*")],
        )
    }) else {
        return;
    };
    if !has_extension(&picked, "zip") {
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

pub(in crate::settings_dialog::handlers) unsafe fn handle_mods_done(hwnd: HWND) {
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
            && let Some(list) = crate::settings_dialog::get_ctrl(hwnd, ID_MOD_LIST)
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
