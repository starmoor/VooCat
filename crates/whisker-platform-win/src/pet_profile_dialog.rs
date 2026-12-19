//! 「我的猫咪」原生 Win32 档案与成长卡片弹窗：macOS 15 分组卡片风格，支持编辑猫名/品种/月龄、调整性格倾向、管理显式记忆、Per-Monitor DPI 与深浅主题热切。
//! 子模块导航：分组卡片几何布局与控件填充 `layout`；显式记忆卡片与编辑器 `memory`；对话性格倾向卡片 `personality`。

mod layout;
mod memory;
mod personality;

use std::{cell::RefCell, io};

use whisker_core::stats::BREEDS;
use whisker_platform::pet_profile::{
    PetProfilePatch, PetProfileView, format_age_with_stage, parse_age_months,
    parse_personality_trait,
};
use whisker_render::ui::PanelSurface;
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{HBRUSH, HDC, InvalidateRect};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::DRAWITEMSTRUCT;
use windows::Win32::UI::WindowsAndMessaging::{
    BN_CLICKED, CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW, DestroyWindow,
    DispatchMessageW, EN_CHANGE, EN_KILLFOCUS, EN_SETFOCUS, GetDlgCtrlID, GetDlgItem, GetMessageW,
    IDCANCEL, IDOK, IsDialogMessageW, LBN_KILLFOCUS, LBN_SETFOCUS, MSG, PostQuitMessage,
    SW_SHOWNORMAL, SWP_NOACTIVATE, SWP_NOZORDER, SendMessageW, SetForegroundWindow, SetWindowPos,
    SetWindowTextW, ShowWindow, TranslateMessage, WINDOW_EX_STYLE, WINDOW_STYLE, WM_CLOSE,
    WM_COMMAND, WM_CTLCOLORBTN, WM_CTLCOLOREDIT, WM_CTLCOLORLISTBOX, WM_CTLCOLORSTATIC,
    WM_DPICHANGED, WM_DRAWITEM, WM_ERASEBKGND, WM_PAINT, WM_SETTINGCHANGE, WS_CAPTION,
    WS_CLIPCHILDREN, WS_SYSMENU,
};
use windows::core::PCWSTR;

use crate::{
    to_io, to_wide,
    ui::{
        DM_GETDEFID, SurfaceRole, UiBrushes, UiFonts, apply_fonts_to_tree, apply_window_chrome,
        center_in_work, ctlcolor_btn, ctlcolor_edit, ctlcolor_listbox, ctlcolor_static,
        cursor_dpi_and_work, def_id_result, init_common_controls, invalidate_logical,
        outer_size_for_client, paint_panel_bg, theme, widgets,
    },
};

use layout::{
    CARDS, CLIENT_H, CLIENT_W, DIVIDERS, FontHandles, ID_AGE_EDIT, ID_BREED_COMBO, ID_EDIT_CHAT,
    ID_EDIT_CLING, ID_EDIT_TSUN, ID_HINT_LABEL, ID_MEM_ADD, ID_MEM_COUNT, ID_MEM_DEL, ID_MEM_INPUT,
    ID_MEM_LIST, ID_NAME_EDIT, ID_STAGE_LABEL, INPUT_FRAMES, LB_ADDSTRING, LB_DELETESTRING,
    LB_GETCURSEL, LB_SETCURSEL, apply_layout, format_memory_count, populate_controls,
};

const DIALOG_CLASS: &str = "VooCatPetProfileDialog";
const CB_GETCURSEL: u32 = 0x0147;
const WIN_STYLE: WINDOW_STYLE = WINDOW_STYLE(WS_CAPTION.0 | WS_SYSMENU.0 | WS_CLIPCHILDREN.0);
const WIN_EX_STYLE: WINDOW_EX_STYLE = WINDOW_EX_STYLE(0);

use memory::MemoryEditor;

struct ProfileDialogState {
    dpi: i32,
    fonts: UiFonts,
    brushes: UiBrushes,
    focused_id: i32,
    hint_is_error: bool,
    memories: MemoryEditor,
    done: bool,
    saved: Option<PetProfilePatch>,
}

thread_local! {
    static ACTIVE: RefCell<Option<ProfileDialogState>> = const { RefCell::new(None) };
}

struct DialogGuard {
    hwnd: HWND,
}

impl Drop for DialogGuard {
    fn drop(&mut self) {
        if !self.hwnd.is_invalid() {
            // SAFETY: 模态窗口句柄归当前 UI 线程独占。
            unsafe {
                let _ = DestroyWindow(self.hwnd);
            }
        }
        ACTIVE.with(|slot| *slot.borrow_mut() = None);
    }
}

fn with_active<R>(f: impl FnOnce(&mut ProfileDialogState) -> R) -> Option<R> {
    ACTIVE
        .try_with(|slot| {
            slot.try_borrow_mut()
                .ok()
                .and_then(|mut g| g.as_mut().map(f))
        })
        .ok()
        .flatten()
}

/// 校验并构造「我的猫咪」档案保存补丁（纯逻辑，供弹窗与离线单测共用）。
#[allow(clippy::too_many_arguments)]
pub(crate) fn validate_profile_patch(
    raw_name: &str,
    breed_idx: usize,
    raw_age: &str,
    raw_clinginess: &str,
    raw_tsundere: &str,
    raw_chattiness: &str,
    add_memories: Vec<String>,
    remove_memories: Vec<String>,
) -> Result<PetProfilePatch, String> {
    let name = raw_name.trim();
    if name.is_empty() {
        return Err("请填写猫咪名字".to_string());
    }
    let age_months = parse_age_months(raw_age).map_err(str::to_string)?;
    let personality_clinginess = parse_personality_trait(raw_clinginess, "粘人度")?;
    let personality_tsundere = parse_personality_trait(raw_tsundere, "傲娇度")?;
    let personality_chattiness = parse_personality_trait(raw_chattiness, "话痨度")?;
    let breed = BREEDS.get(breed_idx).copied().unwrap_or(BREEDS[0]);
    Ok(PetProfilePatch {
        name: name.to_string(),
        breed,
        age_months,
        personality_clinginess,
        personality_tsundere,
        personality_chattiness,
        add_memories,
        remove_memories,
    })
}

/// 打开模态「我的猫咪」档案与成长卡片弹窗；点保存返回补丁，取消或关闭返回 `None`。
pub fn show(view: &PetProfileView) -> io::Result<Option<PetProfilePatch>> {
    if ACTIVE.with(|slot| slot.borrow().is_some()) {
        return Ok(None);
    }
    init_common_controls();
    let class = to_wide(DIALOG_CLASS);
    let title = to_wide("我的猫咪");
    let (dpi, work) = cursor_dpi_and_work();
    let (width, height) = outer_size_for_client(CLIENT_W, CLIENT_H, WIN_STYLE, WIN_EX_STYLE, dpi);
    let (x, y) = center_in_work(width, height, work);

    // SAFETY: 窗口、字体与全局状态由 DialogGuard 统一负责成对销毁。
    unsafe {
        let instance = GetModuleHandleW(None).map_err(to_io)?;
        crate::register_window_class(
            PCWSTR(class.as_ptr()),
            HINSTANCE(instance.0),
            CS_HREDRAW | CS_VREDRAW,
            Some(wnd_proc),
            HBRUSH::default(),
        )?;
        ACTIVE.with(|slot| {
            *slot.borrow_mut() = Some(ProfileDialogState {
                dpi,
                fonts: UiFonts::new(dpi),
                brushes: UiBrushes::new(),
                focused_id: 0,
                hint_is_error: false,
                memories: MemoryEditor::new(&view.memories),
                done: false,
                saved: None,
            });
        });
        let mut guard = DialogGuard {
            hwnd: HWND::default(),
        };
        let hwnd = CreateWindowExW(
            WIN_EX_STYLE,
            PCWSTR(class.as_ptr()),
            PCWSTR(title.as_ptr()),
            WIN_STYLE,
            x,
            y,
            width,
            height,
            None,
            None,
            Some(HINSTANCE(instance.0)),
            None,
        )
        .map_err(to_io)?;
        guard.hwnd = hwnd;
        apply_window_chrome(hwnd);
        crate::settings_dialog::apply_app_icon(hwnd, HINSTANCE(instance.0));

        let fonts_copy = ACTIVE.with(|slot| {
            slot.borrow().as_ref().map(|s| FontHandles {
                body: s.fonts.body,
                semibold: s.fonts.semibold,
                section: s.fonts.section,
                caption: s.fonts.caption,
            })
        });
        if let Some(handles) = fonts_copy {
            populate_controls(hwnd, HINSTANCE(instance.0), dpi, handles, view);
        }
        theme::apply_tree_control_themes(hwnd);
        let _ = ShowWindow(hwnd, SW_SHOWNORMAL);
        let _ = SetForegroundWindow(hwnd);

        let mut msg = MSG::default();
        while !ACTIVE.with(|slot| slot.borrow().as_ref().is_none_or(|s| s.done)) {
            let ret = GetMessageW(&mut msg, None, 0, 0);
            if ret.0 == 0 {
                PostQuitMessage(msg.wParam.0 as i32);
                break;
            }
            if ret.0 < 0 {
                break;
            }
            if !IsDialogMessageW(hwnd, &msg).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        let saved = ACTIVE.with(|slot| slot.borrow_mut().as_mut().and_then(|s| s.saved.take()));
        drop(guard);
        Ok(saved)
    }
}

unsafe fn set_hint(hwnd: HWND, text: &str, is_error: bool) {
    with_active(|s| s.hint_is_error = is_error);
    if let Ok(lbl) = unsafe { GetDlgItem(Some(hwnd), ID_HINT_LABEL) } {
        let wide = to_wide(text);
        unsafe {
            let _ = SetWindowTextW(lbl, PCWSTR(wide.as_ptr()));
            let _ = InvalidateRect(Some(lbl), None, true);
        }
    }
}

unsafe fn refresh_memory_count(hwnd: HWND, count: usize) {
    if let Ok(lbl) = unsafe { GetDlgItem(Some(hwnd), ID_MEM_COUNT) } {
        let text = format_memory_count(count);
        let wide = to_wide(&text);
        unsafe {
            let _ = SetWindowTextW(lbl, PCWSTR(wide.as_ptr()));
            let _ = InvalidateRect(Some(lbl), None, true);
        }
    }
}

unsafe fn handle_add_memory(hwnd: HWND) {
    let Ok(input) = (unsafe { GetDlgItem(Some(hwnd), ID_MEM_INPUT) }) else {
        return;
    };
    let raw = unsafe { crate::window_text(input) };
    let res = with_active(|s| {
        let added = s.memories.add(&raw)?;
        Ok((added, s.memories.len()))
    });
    match res {
        Some(Ok((note, count))) => {
            if let Ok(list) = unsafe { GetDlgItem(Some(hwnd), ID_MEM_LIST) } {
                let wide = to_wide(&note);
                unsafe {
                    let idx = SendMessageW(
                        list,
                        LB_ADDSTRING,
                        Some(WPARAM(0)),
                        Some(LPARAM(wide.as_ptr() as isize)),
                    )
                    .0;
                    if idx >= 0 {
                        SendMessageW(
                            list,
                            LB_SETCURSEL,
                            Some(WPARAM(idx as usize)),
                            Some(LPARAM(0)),
                        );
                    }
                }
            }
            let empty = to_wide("");
            unsafe {
                let _ = SetWindowTextW(input, PCWSTR(empty.as_ptr()));
                refresh_memory_count(hwnd, count);
                set_hint(hwnd, "已加入待保存记忆列表", false);
            }
        }
        Some(Err(err)) => unsafe { set_hint(hwnd, err, true) },
        None => {}
    }
}

unsafe fn handle_remove_memory(hwnd: HWND) {
    let Ok(list) = (unsafe { GetDlgItem(Some(hwnd), ID_MEM_LIST) }) else {
        return;
    };
    let sel = unsafe { SendMessageW(list, LB_GETCURSEL, Some(WPARAM(0)), Some(LPARAM(0))).0 };
    if sel < 0 {
        unsafe { set_hint(hwnd, "请先在列表中选中要忘掉的记忆", true) };
        return;
    }
    let idx = sel as usize;
    let remaining = with_active(|s| s.memories.remove_at(idx).map(|_| s.memories.len())).flatten();
    if let Some(count) = remaining {
        unsafe {
            SendMessageW(list, LB_DELETESTRING, Some(WPARAM(idx)), Some(LPARAM(0)));
            if count > 0 {
                let next_sel = idx.min(count - 1);
                SendMessageW(list, LB_SETCURSEL, Some(WPARAM(next_sel)), Some(LPARAM(0)));
            }
            refresh_memory_count(hwnd, count);
            set_hint(hwnd, "已标记删除，点「保存」后生效", false);
        }
    }
}

unsafe fn refresh_stage_preview(hwnd: HWND) {
    let Ok(age_ctrl) = (unsafe { GetDlgItem(Some(hwnd), ID_AGE_EDIT) }) else {
        return;
    };
    let raw = unsafe { crate::window_text(age_ctrl) };
    let text = match parse_age_months(&raw) {
        Ok(m) => format_age_with_stage(m),
        Err(msg) => msg.to_string(),
    };
    if let Ok(lbl) = unsafe { GetDlgItem(Some(hwnd), ID_STAGE_LABEL) } {
        let wide = to_wide(&text);
        unsafe {
            let _ = SetWindowTextW(lbl, PCWSTR(wide.as_ptr()));
            let _ = InvalidateRect(Some(lbl), None, true);
        }
    }
}

unsafe fn handle_save(hwnd: HWND) {
    let raw_name = unsafe {
        GetDlgItem(Some(hwnd), ID_NAME_EDIT)
            .map(|h| crate::window_text(h))
            .unwrap_or_default()
    };
    let raw_age = unsafe {
        GetDlgItem(Some(hwnd), ID_AGE_EDIT)
            .map(|h| crate::window_text(h))
            .unwrap_or_default()
    };
    let breed_idx = unsafe {
        GetDlgItem(Some(hwnd), ID_BREED_COMBO)
            .map(|h| SendMessageW(h, CB_GETCURSEL, Some(WPARAM(0)), Some(LPARAM(0))).0)
            .unwrap_or(0)
            .max(0) as usize
    };
    let raw_cling = unsafe {
        GetDlgItem(Some(hwnd), ID_EDIT_CLING)
            .map(|h| crate::window_text(h))
            .unwrap_or_default()
    };
    let raw_tsun = unsafe {
        GetDlgItem(Some(hwnd), ID_EDIT_TSUN)
            .map(|h| crate::window_text(h))
            .unwrap_or_default()
    };
    let raw_chat = unsafe {
        GetDlgItem(Some(hwnd), ID_EDIT_CHAT)
            .map(|h| crate::window_text(h))
            .unwrap_or_default()
    };
    let (add_memories, remove_memories) = with_active(|s| s.memories.edits()).unwrap_or_default();
    match validate_profile_patch(
        &raw_name,
        breed_idx,
        &raw_age,
        &raw_cling,
        &raw_tsun,
        &raw_chat,
        add_memories,
        remove_memories,
    ) {
        Ok(patch) => {
            with_active(|s| {
                s.saved = Some(patch);
                s.done = true;
            });
        }
        Err(err) => unsafe {
            set_hint(hwnd, &err, true);
        },
    }
}

unsafe fn handle_dpi_changed(hwnd: HWND, wparam: WPARAM, lparam: LPARAM) {
    let new_dpi = ((wparam.0 & 0xFFFF) as i32).max(96);
    let suggested = unsafe { &*(lparam.0 as *const RECT) };
    let swap = with_active(|s| {
        s.dpi = new_dpi;
        let old_h = s.fonts.handles();
        let next = UiFonts::new(new_dpi);
        let new_h = next.handles();
        (std::mem::replace(&mut s.fonts, next), old_h, new_h)
    });
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            None,
            suggested.left,
            suggested.top,
            suggested.right - suggested.left,
            suggested.bottom - suggested.top,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
        if let Some((old_fonts, old_h, new_h)) = swap {
            apply_fonts_to_tree(hwnd, old_h, new_h, new_dpi);
            drop(old_fonts);
        }
        apply_layout(hwnd, new_dpi);
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            if let Some((dpi, focused)) = with_active(|s| (s.dpi, s.focused_id)) {
                let inputs: Vec<_> = INPUT_FRAMES
                    .iter()
                    .map(|&(id, r)| r.to_input(focused == id))
                    .collect();
                let surface = PanelSurface {
                    bg: theme::current().window_bg,
                    cards: &CARDS,
                    dividers: &DIVIDERS,
                    inputs: &inputs,
                };
                unsafe { paint_panel_bg(hwnd, dpi, &surface) };
            }
            LRESULT(0)
        }
        DM_GETDEFID => def_id_result(IDOK.0),
        WM_DRAWITEM if lparam.0 != 0 => {
            let dis = unsafe { &*(lparam.0 as *const DRAWITEMSTRUCT) };
            let dpi = with_active(|s| s.dpi).unwrap_or(96);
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
            with_active(|s| {
                let (bg_rgba, brush) = if layout::is_window_bg_static(id) {
                    (t.window_bg, s.brushes.window_bg)
                } else {
                    (t.card_bg, s.brushes.card_bg)
                };
                let fg_rgba = if id == ID_HINT_LABEL && s.hint_is_error {
                    t.destructive
                } else if layout::is_secondary_static(id) {
                    t.text_secondary
                } else {
                    t.text_primary
                };
                unsafe { ctlcolor_static(hdc, fg_rgba, bg_rgba, brush) }
            })
            .unwrap_or_else(|| unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) })
        }
        WM_CTLCOLOREDIT => {
            let hdc = HDC(wparam.0 as *mut core::ffi::c_void);
            let ctrl = HWND(lparam.0 as *mut core::ffi::c_void);
            with_active(|s| unsafe { ctlcolor_edit(hdc, ctrl, &s.brushes) })
                .unwrap_or_else(|| unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) })
        }
        WM_CTLCOLORLISTBOX => {
            let hdc = HDC(wparam.0 as *mut core::ffi::c_void);
            with_active(|s| unsafe { ctlcolor_listbox(hdc, &s.brushes) })
                .unwrap_or_else(|| unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) })
        }
        WM_CTLCOLORBTN => {
            let ctrl = HWND(lparam.0 as *mut core::ffi::c_void);
            with_active(|s| unsafe { ctlcolor_btn(ctrl, &s.brushes, SurfaceRole::Window) })
                .unwrap_or_else(|| unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) })
        }
        WM_DPICHANGED if lparam.0 != 0 => {
            unsafe { handle_dpi_changed(hwnd, wparam, lparam) };
            LRESULT(0)
        }
        WM_SETTINGCHANGE if theme::is_immersive_color_change(lparam) => {
            theme::sync_system_theme();
            with_active(|s| s.brushes = UiBrushes::new());
            unsafe {
                apply_window_chrome(hwnd);
                theme::apply_tree_control_themes(hwnd);
                theme::redraw_window_tree(hwnd);
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            let id = (wparam.0 & 0xFFFF) as i32;
            let code = ((wparam.0 >> 16) & 0xFFFF) as u32;
            if id == ID_AGE_EDIT && code == EN_CHANGE {
                unsafe { refresh_stage_preview(hwnd) };
            }
            let focus_changed = (matches!(
                id,
                ID_NAME_EDIT
                    | ID_AGE_EDIT
                    | ID_EDIT_CLING
                    | ID_EDIT_TSUN
                    | ID_EDIT_CHAT
                    | ID_MEM_INPUT
            ) && matches!(code, EN_SETFOCUS | EN_KILLFOCUS))
                || (id == ID_MEM_LIST && matches!(code, LBN_SETFOCUS | LBN_KILLFOCUS));
            if focus_changed {
                let gained = matches!(code, EN_SETFOCUS | LBN_SETFOCUS);
                let next_focus = if gained { id } else { 0 };
                let dpi = with_active(|s| {
                    s.focused_id = next_focus;
                    s.dpi
                })
                .unwrap_or(96);
                if let Some(&(_, r)) = INPUT_FRAMES.iter().find(|&&(fid, _)| fid == id) {
                    unsafe {
                        invalidate_logical(hwnd, dpi, r.x - 4, r.y - 4, r.w + 8, r.h + 8);
                    }
                }
            } else if id == ID_MEM_ADD && code == BN_CLICKED {
                unsafe { handle_add_memory(hwnd) };
            } else if id == ID_MEM_DEL && code == BN_CLICKED {
                unsafe { handle_remove_memory(hwnd) };
            } else if id == IDOK.0 && code == BN_CLICKED {
                unsafe { handle_save(hwnd) };
            } else if id == IDCANCEL.0 && code == BN_CLICKED {
                with_active(|s| s.done = true);
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            with_active(|s| s.done = true);
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }));
    res.unwrap_or_else(|_| unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use whisker_core::stats::Breed;

    #[test]
    fn validates_profile_patch_for_save() {
        let patch = validate_profile_patch(
            "  小橘  ",
            5,
            "18",
            "70",
            "20",
            "85",
            vec!["喜欢晒太阳".into()],
            vec!["旧习惯".into()],
        )
        .expect("有效输入应通过校验");
        assert_eq!(patch.name, "小橘");
        assert_eq!(patch.breed, Breed::Ragdoll);
        assert_eq!(patch.age_months, 18.0);
        assert_eq!(patch.personality_clinginess, 70);
        assert_eq!(patch.personality_tsundere, 20);
        assert_eq!(patch.personality_chattiness, 85);
        assert_eq!(patch.add_memories, vec!["喜欢晒太阳"]);
        assert_eq!(patch.remove_memories, vec!["旧习惯"]);

        assert!(validate_profile_patch("   ", 0, "12", "50", "30", "50", vec![], vec![]).is_err());
        assert!(validate_profile_patch("小橘", 0, "0", "50", "30", "50", vec![], vec![]).is_err());
        assert!(
            validate_profile_patch("小橘", 0, "abc", "50", "30", "50", vec![], vec![]).is_err()
        );
        assert!(
            validate_profile_patch("小橘", 0, "12", "101", "30", "50", vec![], vec![]).is_err()
        );
        assert!(
            validate_profile_patch("小橘", 0, "12", "50", "abc", "50", vec![], vec![]).is_err()
        );
    }
}
