//! 「今日便签」原生 Win32 迷你半透明浮窗：Sequoia 圆角卡片、Per-Monitor DPI、深浅主题热切与今日 5 条专注待办编辑。
//! 子模块导航：几何布局与子控件同步 `layout`。

mod layout;

use std::{cell::RefCell, io};

use whisker_platform::sticky_notes::{MAX_STICKY_NOTES, StickyNoteList};
use whisker_render::ui::{PanelSurface, controls::render_panel_bg_acrylic};
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, DT_END_ELLIPSIS, DT_NOPREFIX, DT_RIGHT, DT_SINGLELINE, DT_VCENTER, EndPaint,
    HBRUSH, HDC, InvalidateRect, PAINTSTRUCT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::DRAWITEMSTRUCT;
use windows::Win32::UI::WindowsAndMessaging::{
    BN_CLICKED, CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW, DestroyWindow,
    DispatchMessageW, EN_KILLFOCUS, EN_SETFOCUS, GWL_EXSTYLE, GetClientRect, GetDlgCtrlID,
    GetDlgItem, GetMessageW, IDCANCEL, IDOK, IsDialogMessageW, LWA_ALPHA, MSG, PostQuitMessage,
    SW_HIDE, SW_SHOWNORMAL, SWP_NOACTIVATE, SWP_NOZORDER, SetForegroundWindow,
    SetLayeredWindowAttributes, SetWindowLongPtrW, SetWindowPos, SetWindowTextW, ShowWindow,
    TranslateMessage, WINDOW_EX_STYLE, WINDOW_STYLE, WM_CLOSE, WM_COMMAND, WM_CTLCOLORBTN,
    WM_CTLCOLOREDIT, WM_CTLCOLORSTATIC, WM_DPICHANGED, WM_DRAWITEM, WM_ERASEBKGND, WM_PAINT,
    WM_SETTINGCHANGE, WS_CAPTION, WS_CLIPCHILDREN, WS_EX_LAYERED, WS_EX_TOPMOST, WS_SYSMENU,
};
use windows::core::PCWSTR;

use crate::{
    to_io, to_wide,
    ui::{
        CompositedLabel, DM_GETDEFID, SurfaceRole, UiBrushes, UiFonts, apply_fonts_to_tree,
        apply_window_chrome, blit_frame, center_in_work, ctlcolor_btn, ctlcolor_edit,
        ctlcolor_static, cursor_dpi_and_work, def_id_result, dpi_scale, init_common_controls,
        invalidate_logical, outer_size_for_client, paint_composited_frame, paint_panel_bg,
        scale_dpi, theme, widgets,
    },
};

use layout::{
    CARDS, CLIENT_H, CLIENT_W, DIVIDERS, FontHandles, ID_COUNT_LABEL, ID_HINT_LABEL, ID_NOTE_ADD,
    ID_NOTE_CLEAR, ID_NOTE_INPUT, ID_ROW_CHECK_BASE, ID_ROW_DEL_BASE, ID_SEC_TITLE, INPUT_FRAMES,
    R_COUNT, R_TITLE, apply_layout, format_progress, populate_controls, sync_list_controls,
};

const WINDOW_CLASS: &str = "VooCatStickyNotesWindow";
const WIN_STYLE: WINDOW_STYLE = WINDOW_STYLE(WS_CAPTION.0 | WS_SYSMENU.0 | WS_CLIPCHILDREN.0);
const WIN_EX_STYLE: WINDOW_EX_STYLE = WINDOW_EX_STYLE(WS_EX_TOPMOST.0);
/// 轻度半透明窗口不透明度（244 / 255 ≈ 95.7%，兼顾桌面透底感与清晰可读性）。
const STICKY_WINDOW_ALPHA: u8 = 244;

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
    dpi: i32,
    fonts: UiFonts,
    brushes: UiBrushes,
    acrylic: bool,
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

/// 打开迷你半透明「今日便签」浮窗；若内容有变更则返回最新列表，无变更返回 `None`。
pub fn show(initial: &StickyNoteList) -> io::Result<Option<StickyNoteList>> {
    if ACTIVE.with(|slot| slot.borrow().is_some()) {
        return Ok(None);
    }
    init_common_controls();
    let class = to_wide(WINDOW_CLASS);
    let title = to_wide("今日便签");
    let (dpi, work) = cursor_dpi_and_work();
    let (width, height) = outer_size_for_client(CLIENT_W, CLIENT_H, WIN_STYLE, WIN_EX_STYLE, dpi);
    let (x, y) = center_in_work(width, height, work);

    // SAFETY: 窗口、字体与线程局部状态由 WindowGuard 统一成对销毁。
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
            *slot.borrow_mut() = Some(StickyWindowState {
                dpi,
                fonts: UiFonts::new(dpi),
                brushes: UiBrushes::new(),
                acrylic: false,
                focused_id: 0,
                hint_is_error: false,
                session: StickyNotesSession::new(initial.clone()),
                done: false,
            });
        });
        let mut guard = WindowGuard {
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
        let acrylic = theme::apply_window_acrylic(hwnd);
        with_active(|s| s.acrylic = acrylic);
        if !acrylic {
            let _ = SetWindowLongPtrW(
                hwnd,
                GWL_EXSTYLE,
                (WIN_EX_STYLE.0 | WS_EX_LAYERED.0) as isize,
            );
            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), STICKY_WINDOW_ALPHA, LWA_ALPHA);
            apply_window_chrome(hwnd);
        }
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
            populate_controls(hwnd, HINSTANCE(instance.0), dpi, handles, initial);
            if acrylic {
                for id in [ID_SEC_TITLE, ID_COUNT_LABEL] {
                    if let Ok(lbl) = GetDlgItem(Some(hwnd), id) {
                        let _ = ShowWindow(lbl, SW_HIDE);
                    }
                }
            }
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
        let result = ACTIVE.with(|slot| {
            slot.borrow_mut()
                .take()
                .and_then(|state| state.session.finish())
        });
        drop(guard);
        Ok(result)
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

unsafe fn refresh_list(hwnd: HWND) {
    if let Some((snapshot, acrylic, dpi)) =
        with_active(|s| (s.session.list().clone(), s.acrylic, s.dpi))
    {
        unsafe { sync_list_controls(hwnd, &snapshot) };
        if acrylic {
            unsafe { invalidate_logical(hwnd, dpi, R_COUNT.x, R_COUNT.y, R_COUNT.w, R_COUNT.h) };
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
            if let Some((dpi, focused, acrylic, section_f, caption_f, progress)) =
                with_active(|s| {
                    (
                        s.dpi,
                        s.focused_id,
                        s.acrylic,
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
                if acrylic {
                    let mut ps = PAINTSTRUCT::default();
                    let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
                    let mut rc = RECT::default();
                    if !hdc.is_invalid() && unsafe { GetClientRect(hwnd, &mut rc).is_ok() } {
                        let pw = rc.right.saturating_sub(rc.left).max(0) as u32;
                        let ph = rc.bottom.saturating_sub(rc.top).max(0) as u32;
                        if let Some(f) =
                            render_panel_bg_acrylic(pw, ph, dpi_scale(dpi), t, &surface)
                        {
                            let title_rc = RECT {
                                left: scale_dpi(R_TITLE.x, dpi),
                                top: scale_dpi(R_TITLE.y, dpi),
                                right: scale_dpi(R_TITLE.x + R_TITLE.w, dpi),
                                bottom: scale_dpi(R_TITLE.y + R_TITLE.h, dpi),
                            };
                            let count_rc = RECT {
                                left: scale_dpi(R_COUNT.x, dpi),
                                top: scale_dpi(R_COUNT.y, dpi),
                                right: scale_dpi(R_COUNT.x + R_COUNT.w, dpi),
                                bottom: scale_dpi(R_COUNT.y + R_COUNT.h, dpi),
                            };
                            let labels = [
                                CompositedLabel::left(
                                    title_rc,
                                    section_f,
                                    t.text_secondary,
                                    "今日便签（最多 5 条）",
                                ),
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
                            if !unsafe { paint_composited_frame(hwnd, hdc, &f, &labels) } {
                                unsafe { blit_frame(hdc, 0, 0, &f) };
                            }
                        }
                    }
                    unsafe {
                        let _ = EndPaint(hwnd, &ps);
                    }
                } else {
                    unsafe { paint_panel_bg(hwnd, dpi, &surface) };
                }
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
            let acrylic = with_active(|s| {
                s.brushes = UiBrushes::new();
                s.acrylic
            })
            .unwrap_or(false);
            unsafe {
                if acrylic {
                    let ok = theme::apply_window_acrylic(hwnd);
                    with_active(|s| s.acrylic = ok);
                } else {
                    apply_window_chrome(hwnd);
                }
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
