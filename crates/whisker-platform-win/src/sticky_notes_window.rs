//! 「今日便签」原生 Win32 无边框圆角毛玻璃浮窗（浮窗壳首个样板）：Per-Monitor DPI、深浅主题热切与今日 5 条专注待办编辑。
//! 子模块导航：几何布局与子控件同步 `layout`。

mod layout;

use std::{cell::RefCell, io};

use whisker_platform::sticky_notes::{MAX_STICKY_NOTES, StickyNoteList};
use whisker_render::ui::PanelSurface;
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    DT_END_ELLIPSIS, DT_NOPREFIX, DT_RIGHT, DT_SINGLELINE, DT_VCENTER, HDC, InvalidateRect,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::DRAWITEMSTRUCT;
use windows::Win32::UI::WindowsAndMessaging::{
    BN_CLICKED, CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW, DestroyWindow,
    DispatchMessageW, EN_KILLFOCUS, EN_SETFOCUS, GetDlgCtrlID, GetDlgItem, GetMessageW, IDCANCEL,
    IDOK, IsDialogMessageW, MSG, PostQuitMessage, SW_SHOWNORMAL, SWP_NOACTIVATE, SWP_NOZORDER,
    SetForegroundWindow, SetWindowPos, SetWindowTextW, ShowWindow, TranslateMessage, WM_CLOSE,
    WM_COMMAND, WM_CTLCOLORBTN, WM_CTLCOLOREDIT, WM_CTLCOLORSTATIC, WM_DPICHANGED, WM_DRAWITEM,
    WM_ERASEBKGND, WM_LBUTTONDOWN, WM_MOUSEMOVE, WM_NCHITTEST, WM_PAINT, WM_SETTINGCHANGE,
};
use windows::core::PCWSTR;

use crate::{
    to_io, to_wide,
    ui::{
        CompositedLabel, DM_GETDEFID, SurfaceRole, UiBrushes, UiFonts, WM_MOUSELEAVE_MSG,
        apply_fonts_to_tree, center_in_work, ctlcolor_btn, ctlcolor_edit, ctlcolor_static,
        cursor_dpi_and_work, def_id_result,
        floating_shell::{
            SHELL_EX_STYLE, SHELL_STYLE, apply_shell_chrome, clear_close_hover, handle_nchittest,
            is_close_click, paint_shell_frame, title_rect, track_close_hover,
        },
        init_common_controls, invalidate_logical, outer_size_for_client, scale_dpi, theme, widgets,
    },
};

use layout::{
    CARDS, CLIENT_H, CLIENT_W, DIVIDERS, FontHandles, ID_HINT_LABEL, ID_NOTE_ADD, ID_NOTE_CLEAR,
    ID_NOTE_INPUT, ID_ROW_CHECK_BASE, ID_ROW_DEL_BASE, INPUT_FRAMES, R_COUNT, apply_layout,
    format_progress, populate_controls, sync_list_controls,
};

const WINDOW_CLASS: &str = "VooCatStickyNotesWindow";

/// 迷你便签窗口的纯内存操作状态机（供 Win32 回调与离线单测共享）。
#[derive(Debug, Clone)]
pub(crate) struct StickyNotesSession {
    list: StickyNoteList,
    dirty: bool,
}

impl StickyNotesSession {
    pub(crate) fn new(initial: StickyNoteList) -> Self {
        Self {
            list: initial,
            dirty: false,
        }
    }

    pub(crate) fn add(&mut self, raw: &str) -> Result<(), &'static str> {
        self.list.add(raw)?;
        self.dirty = true;
        Ok(())
    }

    pub(crate) fn toggle(&mut self, idx: usize) -> Option<bool> {
        let next = self.list.toggle(idx)?;
        self.dirty = true;
        Some(next)
    }

    pub(crate) fn remove(&mut self, idx: usize) -> bool {
        if self.list.remove(idx).is_some() {
            self.dirty = true;
            true
        } else {
            false
        }
    }

    pub(crate) fn clear_completed(&mut self) -> usize {
        let n = self.list.clear_completed();
        if n > 0 {
            self.dirty = true;
        }
        n
    }

    pub(crate) fn list(&self) -> &StickyNoteList {
        &self.list
    }

    pub(crate) fn finish(self) -> Option<StickyNoteList> {
        self.dirty.then_some(self.list)
    }
}

struct StickyWindowState {
    hwnd: HWND,
    dpi: i32,
    fonts: UiFonts,
    brushes: UiBrushes,
    acrylic: bool,
    close_hovered: bool,
    focused_id: i32,
    hint_is_error: bool,
    session: StickyNotesSession,
    done: bool,
}

thread_local! {
    static ACTIVE: RefCell<Option<StickyWindowState>> = const { RefCell::new(None) };
}

struct WindowGuard {
    hwnd: HWND,
}

impl Drop for WindowGuard {
    fn drop(&mut self) {
        if !self.hwnd.is_invalid() {
            // SAFETY: 窗口句柄归当前 UI 线程独占。
            unsafe {
                let _ = DestroyWindow(self.hwnd);
            }
        }
        ACTIVE.with(|slot| *slot.borrow_mut() = None);
    }
}

fn with_active<R>(f: impl FnOnce(&mut StickyWindowState) -> R) -> Option<R> {
    ACTIVE
        .try_with(|slot| {
            slot.try_borrow_mut()
                .ok()
                .and_then(|mut g| g.as_mut().map(f))
        })
        .ok()
        .flatten()
}

fn finish_and_destroy() -> Option<StickyNoteList> {
    let info = ACTIVE
        .try_with(|slot| {
            let mut g = slot.try_borrow_mut().ok()?;
            let state = g.take()?;
            let hwnd = state.hwnd;
            let result = state.session.finish();
            Some((hwnd, result))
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

fn open_window(initial: &StickyNoteList) -> io::Result<HWND> {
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
    let class = to_wide(WINDOW_CLASS);
    let title = to_wide("今日便签");
    let (dpi, work) = cursor_dpi_and_work();
    let (width, height) =
        outer_size_for_client(CLIENT_W, CLIENT_H, SHELL_STYLE, SHELL_EX_STYLE, dpi);
    let (x, y) = center_in_work(width, height, work);

    unsafe {
        let instance = GetModuleHandleW(None).map_err(to_io)?;
        crate::register_window_class(
            PCWSTR(class.as_ptr()),
            HINSTANCE(instance.0),
            CS_HREDRAW | CS_VREDRAW,
            Some(wnd_proc),
            windows::Win32::Graphics::Gdi::HBRUSH::default(),
        )?;
        ACTIVE.with(|slot| {
            *slot.borrow_mut() = Some(StickyWindowState {
                hwnd: HWND::default(),
                dpi,
                fonts: UiFonts::new(dpi),
                brushes: UiBrushes::new(),
                acrylic: false,
                close_hovered: false,
                focused_id: 0,
                hint_is_error: false,
                session: StickyNotesSession::new(initial.clone()),
                done: false,
            });
        });
        let hwnd = match CreateWindowExW(
            SHELL_EX_STYLE,
            PCWSTR(class.as_ptr()),
            PCWSTR(title.as_ptr()),
            SHELL_STYLE,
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
        let acrylic = apply_shell_chrome(hwnd, CLIENT_W, CLIENT_H, dpi);
        with_active(|s| {
            s.hwnd = hwnd;
            s.acrylic = acrylic;
        });
        crate::settings_dialog::apply_app_icon(hwnd, HINSTANCE(instance.0));

        let fonts_copy = ACTIVE.with(|slot| {
            slot.borrow().as_ref().map(|s| FontHandles {
                body: s.fonts.body,
                caption: s.fonts.caption,
            })
        });
        if let Some(handles) = fonts_copy {
            populate_controls(hwnd, HINSTANCE(instance.0), dpi, handles, initial);
        }
        theme::apply_tree_control_themes(hwnd);
        let _ = ShowWindow(hwnd, SW_SHOWNORMAL);
        let _ = SetForegroundWindow(hwnd);
        Ok(hwnd)
    }
}

/// 非阻塞打开「今日便签」浮窗，关闭后通过 `poll_result()` 回收变更。
pub fn open_modeless(initial: &StickyNoteList) -> io::Result<()> {
    let _ = open_window(initial)?;
    Ok(())
}

pub(crate) fn is_dialog_message(msg: &mut MSG) -> bool {
    let Some(hwnd) = with_active(|s| s.hwnd) else {
        return false;
    };
    !hwnd.is_invalid() && unsafe { IsDialogMessageW(hwnd, msg).as_bool() }
}

pub fn poll_result() -> Option<Option<StickyNoteList>> {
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
        let acrylic = apply_shell_chrome(hwnd, CLIENT_W, CLIENT_H, dpi);
        with_active(|s| s.acrylic = acrylic);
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
pub fn show(initial: &StickyNoteList) -> io::Result<Option<StickyNoteList>> {
    if ACTIVE.with(|slot| slot.borrow().is_some()) {
        return Ok(None);
    }
    let hwnd = open_window(initial)?;
    let _guard = WindowGuard { hwnd };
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

unsafe fn refresh_list(hwnd: HWND) {
    if let Some((snapshot, dpi)) = with_active(|s| (s.session.list().clone(), s.dpi)) {
        unsafe {
            sync_list_controls(hwnd, &snapshot);
            invalidate_logical(hwnd, dpi, R_COUNT.x, R_COUNT.y, R_COUNT.w, R_COUNT.h);
        }
    }
}

unsafe fn handle_add_note(hwnd: HWND) {
    let Ok(input) = (unsafe { GetDlgItem(Some(hwnd), ID_NOTE_INPUT) }) else {
        return;
    };
    let raw = unsafe { crate::window_text(input) };
    match with_active(|s| s.session.add(&raw)) {
        Some(Ok(())) => {
            let empty = to_wide("");
            unsafe {
                let _ = SetWindowTextW(input, PCWSTR(empty.as_ptr()));
                refresh_list(hwnd);
                set_hint(hwnd, "已添加今日小目标", false);
            }
        }
        Some(Err(err)) => unsafe { set_hint(hwnd, err, true) },
        None => {}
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
        let acrylic = apply_shell_chrome(hwnd, CLIENT_W, CLIENT_H, new_dpi);
        with_active(|s| s.acrylic = acrylic);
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
        WM_NCHITTEST => {
            let dpi = with_active(|s| s.dpi).unwrap_or(96);
            LRESULT(unsafe { handle_nchittest(hwnd, CLIENT_W, dpi, lparam) })
        }
        WM_MOUSEMOVE => {
            if let Some((dpi, mut hovered)) = with_active(|s| (s.dpi, s.close_hovered))
                && unsafe { track_close_hover(hwnd, CLIENT_W, dpi, lparam, &mut hovered) }
            {
                with_active(|s| s.close_hovered = hovered);
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE_MSG => {
            if let Some((dpi, mut hovered)) = with_active(|s| (s.dpi, s.close_hovered)) {
                unsafe { clear_close_hover(hwnd, CLIENT_W, dpi, &mut hovered) };
                with_active(|s| s.close_hovered = hovered);
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let dpi = with_active(|s| s.dpi).unwrap_or(96);
            if is_close_click(CLIENT_W, dpi, lparam) {
                with_active(|s| s.done = true);
            }
            LRESULT(0)
        }
        WM_PAINT => {
            if let Some((dpi, focused, acrylic, hovered, section_f, caption_f, progress)) =
                with_active(|s| {
                    (
                        s.dpi,
                        s.focused_id,
                        s.acrylic,
                        s.close_hovered,
                        s.fonts.section,
                        s.fonts.caption,
                        format_progress(s.session.list()),
                    )
                })
            {
                let inputs: Vec<_> = INPUT_FRAMES
                    .iter()
                    .map(|&(id, r)| r.to_input(focused == id))
                    .collect();
                let t = theme::current();
                let surface = PanelSurface {
                    bg: t.window_bg,
                    cards: &CARDS,
                    dividers: &DIVIDERS,
                    inputs: &inputs,
                };
                let (tx, ty, tw, th) = title_rect(CLIENT_W);
                let title_rc = RECT {
                    left: scale_dpi(tx, dpi),
                    top: scale_dpi(ty, dpi),
                    right: scale_dpi(tx + tw, dpi),
                    bottom: scale_dpi(ty + th, dpi),
                };
                let count_rc = RECT {
                    left: scale_dpi(R_COUNT.x, dpi),
                    top: scale_dpi(R_COUNT.y, dpi),
                    right: scale_dpi(R_COUNT.x + R_COUNT.w, dpi),
                    bottom: scale_dpi(R_COUNT.y + R_COUNT.h, dpi),
                };
                let labels = [
                    CompositedLabel::left(title_rc, section_f, t.text_primary, "今日便签"),
                    CompositedLabel {
                        rect: count_rc,
                        font: caption_f,
                        color: t.text_secondary,
                        text: &progress,
                        flags: (DT_RIGHT
                            | DT_VCENTER
                            | DT_SINGLELINE
                            | DT_NOPREFIX
                            | DT_END_ELLIPSIS)
                            .0,
                    },
                ];
                unsafe {
                    paint_shell_frame(hwnd, dpi, CLIENT_W, acrylic, hovered, &surface, &labels)
                };
            }
            LRESULT(0)
        }
        DM_GETDEFID => def_id_result(ID_NOTE_ADD),
        WM_DRAWITEM if lparam.0 != 0 => {
            let dis = unsafe { &*(lparam.0 as *const DRAWITEMSTRUCT) };
            let (dpi, acrylic) = with_active(|s| (s.dpi, s.acrylic)).unwrap_or((96, false));
            let handled = if acrylic {
                unsafe { widgets::draw_owner_item_acrylic(dis, dpi, hwnd) }
            } else {
                unsafe { widgets::draw_owner_item(dis, dpi) }
            };
            if handled {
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
                let fg_rgba = if id == ID_HINT_LABEL && s.hint_is_error {
                    t.destructive
                } else if layout::is_secondary_static(id) {
                    t.text_secondary
                } else {
                    t.text_primary
                };
                unsafe { ctlcolor_static(hdc, fg_rgba, t.card_bg, s.brushes.card_bg) }
            })
            .unwrap_or_else(|| unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) })
        }
        WM_CTLCOLOREDIT => {
            let hdc = HDC(wparam.0 as *mut core::ffi::c_void);
            let ctrl = HWND(lparam.0 as *mut core::ffi::c_void);
            with_active(|s| unsafe { ctlcolor_edit(hdc, ctrl, &s.brushes) })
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
            let dpi = with_active(|s| {
                s.brushes = UiBrushes::new();
                s.dpi
            })
            .unwrap_or(96);
            unsafe {
                let acrylic = apply_shell_chrome(hwnd, CLIENT_W, CLIENT_H, dpi);
                with_active(|s| s.acrylic = acrylic);
                theme::apply_tree_control_themes(hwnd);
                theme::redraw_window_tree(hwnd);
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            let id = (wparam.0 & 0xFFFF) as i32;
            let code = ((wparam.0 >> 16) & 0xFFFF) as u32;
            if id == ID_NOTE_INPUT && matches!(code, EN_SETFOCUS | EN_KILLFOCUS) {
                let next_focus = if code == EN_SETFOCUS { id } else { 0 };
                let dpi = with_active(|s| {
                    s.focused_id = next_focus;
                    s.dpi
                })
                .unwrap_or(96);
                let r = INPUT_FRAMES[0].1;
                unsafe {
                    invalidate_logical(hwnd, dpi, r.x - 4, r.y - 4, r.w + 8, r.h + 8);
                }
            } else if code == BN_CLICKED {
                if id == ID_NOTE_ADD {
                    unsafe { handle_add_note(hwnd) };
                } else if id == ID_NOTE_CLEAR {
                    let cleared = with_active(|s| s.session.clear_completed()).unwrap_or(0);
                    unsafe {
                        refresh_list(hwnd);
                        if cleared > 0 {
                            set_hint(hwnd, &format!("已清理 {cleared} 条已完成目标"), false);
                        } else {
                            set_hint(hwnd, "当前没有已完成的目标", false);
                        }
                    }
                } else if (ID_ROW_CHECK_BASE..ID_ROW_CHECK_BASE + MAX_STICKY_NOTES as i32)
                    .contains(&id)
                {
                    let idx = (id - ID_ROW_CHECK_BASE) as usize;
                    if let Some(done) = with_active(|s| s.session.toggle(idx)).flatten() {
                        unsafe {
                            refresh_list(hwnd);
                            set_hint(
                                hwnd,
                                if done {
                                    "完成一项，真棒！"
                                } else {
                                    "已取消勾选"
                                },
                                false,
                            );
                        }
                    }
                } else if (ID_ROW_DEL_BASE..ID_ROW_DEL_BASE + MAX_STICKY_NOTES as i32).contains(&id)
                {
                    let idx = (id - ID_ROW_DEL_BASE) as usize;
                    if with_active(|s| s.session.remove(idx)).unwrap_or(false) {
                        unsafe {
                            refresh_list(hwnd);
                            set_hint(hwnd, "已删除该条目标", false);
                        }
                    }
                } else if id == IDOK.0 || id == IDCANCEL.0 {
                    with_active(|s| s.done = true);
                }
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
    use whisker_core::time::LocalDay;

    #[test]
    fn sticky_notes_session_tracks_dirty_and_edits() {
        let init = StickyNoteList::new(LocalDay(20_261_220));
        assert!(StickyNotesSession::new(init.clone()).finish().is_none());

        let mut session = StickyNotesSession::new(init);
        session.add("复盘今日代码").unwrap();
        session.add("起身喝杯温水").unwrap();
        assert_eq!(session.toggle(0), Some(true));
        assert_eq!(session.clear_completed(), 1);
        assert!(session.remove(0));
        let saved = session.finish().expect("有改动时应返回最新列表");
        assert!(saved.items.is_empty());
    }
}
