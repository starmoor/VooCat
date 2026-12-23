//! 设置面板右栏「Mod 管理」卡片：列表展示、选择状态与按钮同步。
//! 子模块导航：异步动作派发与结果回填 `actions`。

use whisker_platform::settings::{ModEntryView, format_mod_row, mod_handler};
use whisker_render::ui::controls::ButtonKind;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Gdi::InvalidateRect;
use windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
use windows::Win32::UI::WindowsAndMessaging::{SendMessageW, SetWindowTextW};
use windows::core::PCWSTR;

use crate::{to_wide, ui::SurfaceRole};

use super::super::controls::{Builder, R_MOD_LIST, SS_NOPREFIX_VAL, br};
use super::super::{
    ID_MOD_HINT, ID_MOD_IMPORT, ID_MOD_LIST, ID_MOD_RELOAD, ID_MOD_TOGGLE, ID_MOD_UNINSTALL,
    ID_SEC_MODS, LB_ADDSTRING_MSG, LB_GETCURSEL_MSG, LB_SETCURSEL_MSG, with_active,
};

mod actions;
pub(in crate::settings_dialog) use actions::clear_results;
pub(super) use actions::{
    handle_import, handle_mods_done, handle_reload, handle_toggle, handle_uninstall,
};

const LB_RESETCONTENT_MSG: u32 = 0x0184;

/// 构建 Page 3 Card 1「Mod 管理」卡片的列表、状态提示与操作按钮。
pub(in crate::settings_dialog) unsafe fn populate_mods_card(b: &Builder) {
    let entries = with_active(|s| s.mods.clone()).unwrap_or_default();
    let count = entries.len();
    unsafe {
        b.label(ID_SEC_MODS, "Mod 管理", br(212, 274, 88, 18), true);
        let _ = b.button(
            ID_MOD_TOGGLE,
            "禁用",
            br(416, 270, 72, 26),
            ButtonKind::Secondary,
            SurfaceRole::Card,
        );
        let _ = b.button(
            ID_MOD_RELOAD,
            "重载",
            br(494, 270, 66, 26),
            ButtonKind::Secondary,
            SurfaceRole::Card,
        );
        let _ = b.button(
            ID_MOD_IMPORT,
            "导入 .zip…",
            br(566, 270, 96, 26),
            ButtonKind::Secondary,
            SurfaceRole::Card,
        );
        let _ = b.button(
            ID_MOD_UNINSTALL,
            "卸载",
            br(668, 270, 76, 26),
            ButtonKind::Destructive,
            SurfaceRole::Card,
        );
        let list = b.listbox(ID_MOD_LIST, R_MOD_LIST);
        fill_listbox(list, &entries, None);
        b.label_with(
            ID_MOD_HINT,
            "",
            br(212, 400, 532, 28),
            b.fonts.caption,
            SS_NOPREFIX_VAL,
        );
        sync_buttons(b.host);
        let default_hint = if count == 0 {
            "暂无已加载的 Mod，可点击「导入 .zip…」添加。".to_string()
        } else {
            entries
                .first()
                .map(entry_hint)
                .unwrap_or_else(|| format!("共 {count} 个 Mod（改动在关闭设置后生效）"))
        };
        set_hint(b.host, &default_hint);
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
    if let Some(ctrl) = unsafe { crate::settings_dialog::get_ctrl(hwnd, ID_MOD_HINT) } {
        let wide = to_wide(text);
        unsafe {
            let _ = SetWindowTextW(ctrl, PCWSTR(wide.as_ptr()));
            let _ = InvalidateRect(Some(ctrl), None, true);
        }
    }
}

unsafe fn set_btn_enabled(hwnd: HWND, id: i32, enabled: bool) {
    if let Some(btn) = unsafe { crate::settings_dialog::get_ctrl(hwnd, id) } {
        unsafe {
            let _ = EnableWindow(btn, enabled);
            let _ = InvalidateRect(Some(btn), None, false);
        }
    }
}

unsafe fn selected_entry(hwnd: HWND) -> Option<ModEntryView> {
    let list = unsafe { crate::settings_dialog::get_ctrl(hwnd, ID_MOD_LIST) }?;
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
    if let Some(toggle_btn) = unsafe { crate::settings_dialog::get_ctrl(hwnd, ID_MOD_TOGGLE) } {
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
