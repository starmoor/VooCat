//! 「我的猫咪」原生 Win32 档案卡片弹窗：macOS 15 分组卡片风格，含顶部实时品种头像卡、基础档案编辑、对话性格三档胶囊、显式记忆本、Per-Monitor DPI 与深浅主题热切。
//! 子模块导航：绘制与交互处理 `actions`；顶部实时品种头像 `avatar`；分组卡片几何布局与控件填充 `layout`；显式记忆卡片与编辑器 `memory`；对话性格三档胶囊卡片 `personality`；补丁校验单元测试 `tests`。

mod actions;
mod avatar;
mod layout;
mod memory;
mod personality;
#[cfg(test)]
mod tests;

use std::{cell::RefCell, io};

use whisker_core::stats::Breed;
#[cfg(test)]
pub(crate) use whisker_platform::pet_profile::validate_profile_patch;
use whisker_platform::pet_profile::{PetProfilePatch, PetProfileView};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{HBRUSH, HDC};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::DRAWITEMSTRUCT;
use windows::Win32::UI::WindowsAndMessaging::{
    BN_CLICKED, CBN_SELCHANGE, CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW,
    DestroyWindow, DispatchMessageW, EN_CHANGE, EN_KILLFOCUS, EN_SETFOCUS, GetDlgCtrlID,
    GetMessageW, IDCANCEL, IDOK, IsDialogMessageW, LBN_KILLFOCUS, LBN_SETFOCUS, MSG,
    PostQuitMessage, SW_SHOWNORMAL, SetForegroundWindow, ShowWindow, TranslateMessage,
    WINDOW_EX_STYLE, WINDOW_STYLE, WM_CLOSE, WM_COMMAND, WM_CTLCOLORBTN, WM_CTLCOLOREDIT,
    WM_CTLCOLORLISTBOX, WM_CTLCOLORSTATIC, WM_DPICHANGED, WM_DRAWITEM, WM_ERASEBKGND, WM_PAINT,
    WM_SETTINGCHANGE, WS_CAPTION, WS_CLIPCHILDREN, WS_SYSMENU,
};
use windows::core::PCWSTR;

use crate::{
    to_io, to_wide,
    ui::{
        DM_GETDEFID, SurfaceRole, UiBrushes, UiFonts, apply_fonts_to_tree, apply_window_chrome,
        center_in_work, ctlcolor_btn, ctlcolor_edit, ctlcolor_listbox, ctlcolor_static,
        cursor_dpi_and_work, def_id_result, init_common_controls, invalidate_logical,
        outer_size_for_client, theme, widgets,
    },
};

use actions::{
    handle_add_memory, handle_breed_changed, handle_dpi_changed, handle_remove_memory, handle_save,
    paint_profile_window, refresh_hero_header, refresh_stage_preview,
};
use layout::{
    CLIENT_H, CLIENT_W, FontHandles, ID_AGE_EDIT, ID_BREED_COMBO, ID_HINT_LABEL, ID_MEM_ADD,
    ID_MEM_DEL, ID_MEM_INPUT, ID_MEM_LIST, ID_NAME_EDIT, INPUT_FRAMES, populate_controls,
};
use memory::MemoryEditor;

const DIALOG_CLASS: &str = "VooCatPetProfileDialog";
const CB_GETCURSEL: u32 = 0x0147;
const WIN_STYLE: WINDOW_STYLE = WINDOW_STYLE(WS_CAPTION.0 | WS_SYSMENU.0 | WS_CLIPCHILDREN.0);
const WIN_EX_STYLE: WINDOW_EX_STYLE = WINDOW_EX_STYLE(0);

struct ProfileDialogState {
    hwnd: HWND,
    dpi: i32,
    fonts: UiFonts,
    brushes: UiBrushes,
    focused_id: i32,
    hint_is_error: bool,
    selected_breed: Breed,
    initial_traits: (u8, u8, u8),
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

fn finish_and_destroy() -> Option<PetProfilePatch> {
    let info = ACTIVE
        .try_with(|slot| {
            let mut g = slot.try_borrow_mut().ok()?;
            let mut state = g.take()?;
            let saved = state.saved.take();
            let hwnd = state.hwnd;
            drop(state);
            Some((hwnd, saved))
        })
        .ok()
        .flatten()?;
    if !info.0.is_invalid() {
        unsafe {
            let _ = DestroyWindow(info.0);
        }
    }
    info.1
}

fn open_window(view: &PetProfileView) -> io::Result<HWND> {
    if let Some(existing) = with_active(|s| s.hwnd)
        && !existing.is_invalid()
    {
        unsafe {
            let _ = ShowWindow(existing, SW_SHOWNORMAL);
            let _ = SetForegroundWindow(existing);
        }
        return Ok(existing);
    }
    init_common_controls();
    let class = to_wide(DIALOG_CLASS);
    let title = to_wide("我的猫咪");
    let (dpi, work) = cursor_dpi_and_work();
    let (width, height) = outer_size_for_client(CLIENT_W, CLIENT_H, WIN_STYLE, WIN_EX_STYLE, dpi);
    let (x, y) = center_in_work(width, height, work);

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
                hwnd: HWND::default(),
                dpi,
                fonts: UiFonts::new(dpi),
                brushes: UiBrushes::new(),
                focused_id: 0,
                hint_is_error: false,
                selected_breed: view.breed,
                initial_traits: (
                    view.personality_clinginess,
                    view.personality_tsundere,
                    view.personality_chattiness,
                ),
                memories: MemoryEditor::new(&view.memories),
                done: false,
                saved: None,
            });
        });
        let hwnd = match CreateWindowExW(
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
        ) {
            Ok(h) => h,
            Err(e) => {
                let _ = finish_and_destroy();
                return Err(to_io(e));
            }
        };
        with_active(|s| s.hwnd = hwnd);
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
        Ok(hwnd)
    }
}

/// 非阻塞打开「我的猫咪」档案窗口，保存或取消后通过 `poll_result()` 回收结果。
pub fn open_modeless(view: &PetProfileView) -> io::Result<()> {
    let _ = open_window(view)?;
    Ok(())
}

pub(crate) fn is_dialog_message(msg: &mut MSG) -> bool {
    let Some(hwnd) = with_active(|s| s.hwnd) else {
        return false;
    };
    !hwnd.is_invalid() && unsafe { IsDialogMessageW(hwnd, msg).as_bool() }
}

pub fn poll_result() -> Option<Option<PetProfilePatch>> {
    let done = with_active(|s| s.done).unwrap_or(false);
    done.then(finish_and_destroy)
}

pub(crate) fn refresh_appearance(font_changed: bool) {
    let Some((hwnd, dpi, swap)) = with_active(|s| {
        s.brushes = UiBrushes::new();
        let swap = font_changed.then(|| {
            let old_h = s.fonts.handles();
            let next = UiFonts::new(s.dpi);
            let new_h = next.handles();
            (std::mem::replace(&mut s.fonts, next), old_h, new_h)
        });
        (s.hwnd, s.dpi, swap)
    }) else {
        return;
    };
    if hwnd.is_invalid() {
        return;
    }
    unsafe {
        if let Some((old_fonts, old_h, new_h)) = swap {
            apply_fonts_to_tree(hwnd, old_h, new_h, dpi);
            drop(old_fonts);
        }
        apply_window_chrome(hwnd);
        theme::apply_tree_control_themes(hwnd);
        theme::redraw_window_tree(hwnd);
    }
}

pub(crate) fn close() {
    if with_active(|_| ()).is_some() {
        let _ = finish_and_destroy();
    }
}

/// 兼容旧调用方的模态打开入口。
pub fn show(view: &PetProfileView) -> io::Result<Option<PetProfilePatch>> {
    if ACTIVE.with(|slot| slot.borrow().is_some()) {
        return Ok(None);
    }
    let hwnd = open_window(view)?;
    let _guard = DialogGuard { hwnd };
    unsafe {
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
    }
    std::mem::forget(_guard);
    Ok(finish_and_destroy())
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
            if let Some((dpi, focused, breed)) =
                with_active(|s| (s.dpi, s.focused_id, s.selected_breed))
            {
                unsafe { paint_profile_window(hwnd, dpi, focused, breed) };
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
            } else if id == ID_NAME_EDIT && code == EN_CHANGE {
                unsafe { refresh_hero_header(hwnd) };
            } else if id == ID_BREED_COMBO && code == CBN_SELCHANGE {
                unsafe { handle_breed_changed(hwnd) };
            }
            let focus_changed = (matches!(id, ID_NAME_EDIT | ID_AGE_EDIT | ID_MEM_INPUT)
                && matches!(code, EN_SETFOCUS | EN_KILLFOCUS))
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
