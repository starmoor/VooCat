//! 设置面板的消息分发、自绘背景、焦点环、DPI 切换与提醒/实例/数据目录操作辅助函数。

use std::path::Path;

use whisker_render::ui::{PanelSurface, colorref};
use windows::Win32::Foundation::COLORREF;
use windows::Win32::Graphics::Gdi::{
    HDC, InvalidateRect, OPAQUE, SetBkColor, SetBkMode, SetTextColor,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoCreateInstance,
    CoInitializeEx, CoTaskMemFree, CoUninitialize,
};
use windows::Win32::UI::Controls::DRAWITEMSTRUCT;
use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows::Win32::UI::Shell::{
    FOS_FORCEFILESYSTEM, FOS_PATHMUSTEXIST, FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog,
    IShellItem, SHCreateItemFromParsingName, SIGDN_FILESYSPATH, ShellExecuteW,
};
use windows::core::w;

use crate::ui::{
    DM_GETDEFID, ctlcolor_edit, ctlcolor_listbox, ctlcolor_static, def_id_result,
    invalidate_logical, paint_panel_bg, scale_dpi, theme, widgets,
};

use super::controls::{CARDS, DIVIDERS, FontHandles, INPUT_FRAMES, apply_layout};
use super::*;

pub(super) unsafe extern "system" fn dialog_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // 拦截任何意外 panic，绝不让 unwinding 穿过 Win32 extern "system" 边界。
    std::panic::catch_unwind(|| unsafe { dialog_proc_inner(hwnd, msg, wparam, lparam) })
        .unwrap_or_else(|_| unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) })
}

unsafe fn paint_dialog(hwnd: HWND) {
    let Some((dpi, focused_id)) = with_active(|s| (s.dpi, s.focused_id)) else {
        return;
    };
    let inputs = INPUT_FRAMES.map(|(id, r)| r.to_input(focused_id == id));
    let surface = PanelSurface {
        bg: theme::current().window_bg,
        cards: &CARDS,
        dividers: &DIVIDERS,
        inputs: &inputs,
    };
    unsafe { paint_panel_bg(hwnd, dpi, &surface) };
}

unsafe fn handle_dpi_changed(hwnd: HWND, wparam: WPARAM, lparam: LPARAM) {
    let new_dpi = (wparam.0 & 0xFFFF).max(96) as i32;
    let suggested = unsafe { *(lparam.0 as *const RECT) };
    let next_fonts = UiFonts::new(new_dpi);
    let handles = FontHandles {
        body: next_fonts.body,
        semibold: next_fonts.semibold,
        section: next_fonts.section,
        caption: next_fonts.caption,
    };
    let Some(old_fonts) = with_active(|s| {
        s.dpi = new_dpi;
        std::mem::replace(&mut s.fonts, next_fonts)
    }) else {
        return;
    };
    // SAFETY: 新字体已存入 `DialogState`，所有子控件切换完成后再释放 `old_fonts`。
    unsafe { apply_layout(hwnd, new_dpi, handles) };
    drop(old_fonts);
    let (ow, oh) = outer_size_for_client(CLIENT_W, CLIENT_H, WIN_STYLE, WIN_EX_STYLE, new_dpi);
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            None,
            suggested.left,
            suggested.top,
            ow,
            oh,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
        theme::apply_window_chrome(hwnd);
        theme::apply_tree_control_themes(hwnd);
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
}

fn update_focus_ring(hwnd: HWND, id: i32, gained: bool) {
    let changed = with_active(|s| {
        let prev = s.focused_id;
        let next = if gained {
            id
        } else if prev == id {
            0
        } else {
            prev
        };
        s.focused_id = next;
        (prev != next).then_some((s.dpi, prev, next))
    })
    .flatten();
    if let Some((dpi, prev, next)) = changed {
        for target in [prev, next] {
            if let Some((_, r)) = INPUT_FRAMES.iter().find(|&&(fid, _)| fid == target) {
                unsafe { invalidate_logical(hwnd, dpi, r.x - 4, r.y - 4, r.w + 8, r.h + 8) };
            }
        }
    }
}

unsafe fn focus_clicked_input(hwnd: HWND, lparam: LPARAM) {
    let px = (lparam.0 & 0xFFFF) as i16 as i32;
    let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
    let Some(dpi) = with_active(|s| s.dpi) else {
        return;
    };
    for &(id, r) in &INPUT_FRAMES {
        if px >= scale_dpi(r.x, dpi)
            && px < scale_dpi(r.x + r.w, dpi)
            && py >= scale_dpi(r.y, dpi)
            && py < scale_dpi(r.y + r.h, dpi)
            && let Ok(ctrl) = unsafe { GetDlgItem(Some(hwnd), id) }
        {
            unsafe {
                let _ = SetFocus(Some(ctrl));
            }
            break;
        }
    }
}

pub(super) unsafe fn dialog_proc_inner(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            unsafe { paint_dialog(hwnd) };
            LRESULT(0)
        }
        DM_GETDEFID => def_id_result(ID_SAVE),
        WM_DRAWITEM if lparam.0 != 0 => {
            let dpi = with_active(|s| s.dpi).unwrap_or(96);
            let dis = unsafe { &*(lparam.0 as *const DRAWITEMSTRUCT) };
            if unsafe { widgets::draw_owner_item(dis, dpi) } {
                LRESULT(1)
            } else {
                unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
            }
        }
        WM_CTLCOLORSTATIC => {
            let hdc = HDC(wparam.0 as *mut core::ffi::c_void);
            let ctrl = HWND(lparam.0 as *mut core::ffi::c_void);
            let id = unsafe { GetDlgCtrlID(ctrl) };
            let t = theme::current();
            let res = with_active(|s| {
                if id == ID_DATA_DIR {
                    unsafe {
                        SetTextColor(hdc, COLORREF(colorref(t.text_primary)));
                        SetBkColor(hdc, COLORREF(colorref(t.input_bg)));
                        SetBkMode(hdc, OPAQUE);
                    }
                    return LRESULT(s.brushes.input_bg.0 as isize);
                }
                let (fg, bg, brush) = if (ID_SEC_LLM..=ID_SEC_INST).contains(&id) {
                    (t.text_secondary, t.window_bg, s.brushes.window_bg)
                } else if id == ID_UNIT_EVERY || id == ID_UNIT_MIN || id == ID_DATA_DIR_HINT {
                    (t.text_secondary, t.card_bg, s.brushes.card_bg)
                } else {
                    (t.text_primary, t.card_bg, s.brushes.card_bg)
                };
                unsafe { ctlcolor_static(hdc, fg, bg, brush) }
            });
            res.unwrap_or_else(|| unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) })
        }
        WM_CTLCOLOREDIT => {
            let hdc = HDC(wparam.0 as *mut core::ffi::c_void);
            let ctrl = HWND(lparam.0 as *mut core::ffi::c_void);
            let res = with_active(|s| unsafe { ctlcolor_edit(hdc, ctrl, &s.brushes) });
            res.unwrap_or_else(|| unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) })
        }
        WM_CTLCOLORLISTBOX => {
            let hdc = HDC(wparam.0 as *mut core::ffi::c_void);
            let res = with_active(|s| unsafe { ctlcolor_listbox(hdc, &s.brushes) });
            res.unwrap_or_else(|| unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) })
        }
        WM_LBUTTONDOWN => {
            unsafe { focus_clicked_input(hwnd, lparam) };
            LRESULT(0)
        }
        WM_DPICHANGED if lparam.0 != 0 => {
            unsafe { handle_dpi_changed(hwnd, wparam, lparam) };
            LRESULT(0)
        }
        WM_SETTINGCHANGE if theme::is_immersive_color_change(lparam) => {
            theme::sync_system_theme();
            LRESULT(0)
        }
        WM_COMMAND => {
            let id = (wparam.0 & 0xFFFF) as i32;
            let notify = ((wparam.0 >> 16) & 0xFFFF) as u32;
            if id == ID_REM_LIST || id == ID_INST_LIST {
                if notify == LBN_SETFOCUS {
                    update_focus_ring(hwnd, id, true);
                } else if notify == LBN_KILLFOCUS {
                    update_focus_ring(hwnd, id, false);
                }
                return LRESULT(0);
            }
            if INPUT_FRAMES.iter().any(|&(fid, _)| fid == id) {
                if notify == EN_SETFOCUS {
                    update_focus_ring(hwnd, id, true);
                } else if notify == EN_KILLFOCUS {
                    update_focus_ring(hwnd, id, false);
                }
                return LRESULT(0);
            }
            if notify != BN_CLICKED {
                return LRESULT(0);
            }
            match id {
                ID_DATA_DIR_OPEN => unsafe { handle_open_data_dir(hwnd) },
                ID_DATA_DIR_CHANGE => unsafe { handle_change_data_dir(hwnd) },
                ID_REM_ADD => unsafe { handle_add_reminder(hwnd) },
                ID_REM_DEL => unsafe { handle_remove_reminder(hwnd) },
                ID_INST_NEW => {
                    with_active(|state| state.start_new_instance = true);
                }
                ID_INST_STOP => unsafe { handle_stop_instance(hwnd) },
                ID_INST_DEL => unsafe { handle_delete_instance(hwnd) },
                ID_SAVE => unsafe { handle_save(hwnd) },
                ID_CANCEL => {
                    with_active(|state| state.done = true);
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            with_active(|state| state.done = true);
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

pub(super) unsafe fn read_text(hwnd: HWND, id: i32) -> String {
    let Ok(ctrl) = (unsafe { GetDlgItem(Some(hwnd), id) }) else {
        return String::new();
    };
    unsafe { crate::window_text(ctrl) }.trim().to_string()
}

pub(super) unsafe fn is_checked(hwnd: HWND, id: i32) -> bool {
    let Ok(ctrl) = (unsafe { GetDlgItem(Some(hwnd), id) }) else {
        return false;
    };
    unsafe { SendMessageW(ctrl, BM_GETCHECK_MSG, None, None).0 as usize == BST_CHECKED_VAL }
}

struct ComGuard;

impl Drop for ComGuard {
    fn drop(&mut self) {
        // SAFETY: 仅在对应 CoInitializeEx 返回成功时构造，且晚于全部 COM 接口析构。
        unsafe { CoUninitialize() };
    }
}

unsafe fn handle_open_data_dir(hwnd: HWND) {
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

unsafe fn handle_change_data_dir(hwnd: HWND) {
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
        && let Ok(ctrl) = unsafe { GetDlgItem(Some(hwnd), ID_DATA_DIR_HINT) }
    {
        let w = to_wide(&text);
        unsafe {
            let _ = SetWindowTextW(ctrl, PCWSTR(w.as_ptr()));
            let _ = InvalidateRect(Some(ctrl), None, true);
        }
    }
}

unsafe fn handle_add_reminder(hwnd: HWND) {
    let text = unsafe { read_text(hwnd, ID_REM_TEXT) };
    let every = unsafe { read_text(hwnd, ID_REM_EVERY) }
        .parse::<u64>()
        .unwrap_or(0);
    if text.is_empty() || !(5..=1440).contains(&every) {
        return;
    }
    let window = unsafe { read_text(hwnd, ID_REM_WINDOW) };
    let (from, to) = match window.split_once('-') {
        Some((a, b)) if !a.trim().is_empty() && !b.trim().is_empty() => {
            (Some(a.trim().to_string()), Some(b.trim().to_string()))
        }
        _ => (None, None),
    };
    let display = if let (Some(f), Some(t)) = (&from, &to) {
        format!("{text}  每 {every} 分钟  ({f}-{t})")
    } else {
        format!("{text}  每 {every} 分钟")
    };
    if let Ok(list) = unsafe { GetDlgItem(Some(hwnd), ID_REM_LIST) } {
        let w = to_wide(&display);
        unsafe {
            SendMessageW(
                list,
                LB_ADDSTRING_MSG,
                None,
                Some(LPARAM(w.as_ptr() as isize)),
            );
        }
    }
    if let Ok(ctrl) = unsafe { GetDlgItem(Some(hwnd), ID_REM_TEXT) } {
        let empty = to_wide("");
        unsafe {
            let _ = SetWindowTextW(ctrl, PCWSTR(empty.as_ptr()));
        }
    }
    with_active(|state| {
        state.reminders.push(ReminderSlot::Added(NewReminder {
            text,
            every_minutes: every,
            from,
            to,
        }));
    });
}

unsafe fn handle_remove_reminder(hwnd: HWND) {
    let Ok(list) = (unsafe { GetDlgItem(Some(hwnd), ID_REM_LIST) }) else {
        return;
    };
    let sel = unsafe { SendMessageW(list, LB_GETCURSEL_MSG, None, None).0 };
    if sel < 0 {
        return;
    }
    let idx = sel as usize;
    let removed = with_active(|state| {
        if idx < state.reminders.len() {
            if let ReminderSlot::Existing(existing_id) = state.reminders.remove(idx) {
                state.remove_reminder_ids.push(existing_id);
            }
            true
        } else {
            false
        }
    })
    .unwrap_or(false);
    if removed {
        unsafe {
            SendMessageW(list, LB_DELETESTRING_MSG, Some(WPARAM(idx)), None);
        }
    }
}

unsafe fn handle_stop_instance(hwnd: HWND) {
    let Ok(list) = (unsafe { GetDlgItem(Some(hwnd), ID_INST_LIST) }) else {
        return;
    };
    let sel = unsafe { SendMessageW(list, LB_GETCURSEL_MSG, None, None).0 };
    if sel < 0 {
        return;
    }
    let idx = sel as usize;
    let removed = with_active(|state| {
        if idx < state.instances.len() {
            let item = state.instances.remove(idx);
            if !state.stop_instance_ids.contains(&item.id) {
                state.stop_instance_ids.push(item.id);
            }
            true
        } else {
            false
        }
    })
    .unwrap_or(false);
    if removed {
        unsafe {
            SendMessageW(list, LB_DELETESTRING_MSG, Some(WPARAM(idx)), None);
        }
    }
}

unsafe fn handle_delete_instance(hwnd: HWND) {
    let Ok(list) = (unsafe { GetDlgItem(Some(hwnd), ID_INST_LIST) }) else {
        return;
    };
    let sel = unsafe { SendMessageW(list, LB_GETCURSEL_MSG, None, None).0 };
    if sel < 0 {
        return;
    }
    let idx = sel as usize;
    let Some((item, data_dir)) = with_active(|state| {
        state
            .instances
            .get(idx)
            .cloned()
            .map(|it| (it, state.current_data_dir.clone()))
    })
    .flatten() else {
        return;
    };
    if !whisker_core::paths::is_safe_id(&item.id) {
        return;
    }
    let prompt = if item.is_self {
        format!(
            "确定删除当前正在运行的实例「{}」吗？\n\n将永久删除该实例的档案与日志，并退出当前实例。\n若这是最后一个实例，下次启动将自动进入开箱。",
            item.id
        )
    } else {
        format!(
            "确定删除实例「{}」吗？\n\n将永久删除该实例的档案与日志，此操作不可恢复。",
            item.id
        )
    };
    let msg_w = to_wide(&prompt);
    let title_w = to_wide("确认删除实例");
    // SAFETY: 确认弹窗前已释放 ACTIVE 借用，防止模态消息循环重入借用冲突。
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
    if item.is_self {
        whisker_platform::settings::push_delete_instance(item.id);
        let _ = with_active(|state| state.done = true);
        return;
    }
    if !item.running {
        let inst_dir = Path::new(&data_dir).join("instances").join(&item.id);
        let _ = std::fs::remove_dir_all(&inst_dir);
        let peer = Path::new(&data_dir)
            .join("shared")
            .join("peers")
            .join(format!("{}.json", item.id));
        let _ = std::fs::remove_file(&peer);
    } else {
        whisker_platform::settings::push_delete_instance(item.id.clone());
    }
    let removed = with_active(|state| {
        if let Some(pos) = state.instances.iter().position(|it| it.id == item.id) {
            state.instances.remove(pos);
            if item.running && !state.stop_instance_ids.contains(&item.id) {
                state.stop_instance_ids.push(item.id.clone());
            }
            Some(pos)
        } else {
            None
        }
    })
    .flatten();
    if let Some(pos) = removed {
        unsafe {
            SendMessageW(list, LB_DELETESTRING_MSG, Some(WPARAM(pos)), None);
        }
    }
}
