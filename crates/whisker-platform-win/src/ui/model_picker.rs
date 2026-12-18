//! 可滚动的模型候选下拉弹窗：供呼叫喵星与设置面板复用，支持长列表滚轮/滚动条、键盘确认与深浅主题。
//! 弹窗以宿主窗口为 owner，自动通过 `GA_ROOTOWNER` 归入自家窗口并排除出前景时长统计。
//! 子模块导航：弹窗与列表框窗口过程 `wndproc`。

use std::cell::RefCell;

use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::HBRUSH;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, DispatchMessageW, GetMessageW, LB_ADDSTRING, LB_SETCURSEL,
    LB_SETITEMHEIGHT, LBS_NOINTEGRALHEIGHT, LBS_NOTIFY, MSG, PostMessageW, PostQuitMessage,
    SW_SHOW, SendMessageW, ShowWindow, TranslateMessage, WINDOW_EX_STYLE, WINDOW_STYLE, WM_NULL,
    WNDCLASS_STYLES, WS_CHILD, WS_CLIPCHILDREN, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
    WS_VISIBLE, WS_VSCROLL,
};
use windows::core::{PCWSTR, w};

use crate::{register_window_class, to_wide};

use super::{
    UiBrushes, UiFonts, apply_window_chrome, clamp_to_work, dpi_for_window, scale_dpi,
    set_child_font, theme, work_area_for_point,
};

mod wndproc;
use wndproc::{picker_wndproc, subclass_list};

const PICKER_CLASS: PCWSTR = w!("VooCatModelPicker");
const LIST_CLASS: PCWSTR = w!("LISTBOX");
const MAX_VISIBLE_ROWS: usize = 10;

struct PickerState {
    hwnd: HWND,
    brushes: UiBrushes,
    count: usize,
    picked: Option<usize>,
    done: bool,
    armed: bool,
}

thread_local! {
    static ACTIVE_PICKER: RefCell<Option<PickerState>> = const { RefCell::new(None) };
}

fn with_picker<R>(f: impl FnOnce(&mut PickerState) -> R) -> Option<R> {
    ACTIVE_PICKER
        .try_with(|slot| {
            slot.try_borrow_mut()
                .ok()
                .and_then(|mut g| g.as_mut().map(f))
        })
        .ok()
        .flatten()
}

fn finish_picker(picked: Option<usize>) {
    let hwnd = with_picker(|st| {
        if let Some(idx) = picked
            && idx < st.count
        {
            st.picked = Some(idx);
        }
        st.done = true;
        st.hwnd
    });
    if let Some(hwnd) = hwnd.filter(|h| !h.is_invalid()) {
        // SAFETY: 投递 `WM_NULL` 唤醒当前线程的 `GetMessageW` 以便尽快退出弹窗循环。
        unsafe {
            let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        }
    }
}

struct PickerGuard {
    hwnd: HWND,
    _fonts: UiFonts,
    _brushes_backup: Option<UiBrushes>,
}

impl Drop for PickerGuard {
    fn drop(&mut self) {
        let taken = ACTIVE_PICKER
            .try_with(|slot| slot.try_borrow_mut().ok().and_then(|mut g| g.take()))
            .ok()
            .flatten();
        // 先保留画刷到窗口销毁之后，再随结构体析构释放字体与画刷。
        self._brushes_backup = taken.map(|st| st.brushes);
        if !self.hwnd.is_invalid() {
            // SAFETY: 句柄由 `popup` 在当前 UI 线程创建并独占持有。
            unsafe {
                let _ = DestroyWindow(self.hwnd);
            }
        }
    }
}

fn compute_popup_rect(
    anchor: RECT,
    work: RECT,
    count: usize,
    dpi: i32,
) -> (i32, i32, i32, i32, i32, i32) {
    let border = scale_dpi(2, dpi).max(1);
    let row_h = scale_dpi(24, dpi).max(18);
    let gap = scale_dpi(2, dpi);
    let max_work_h = work.bottom.saturating_sub(work.top).max(row_h + border * 2);
    let max_work_w = work.right.saturating_sub(work.left).max(160);
    let rows = count.clamp(1, MAX_VISIBLE_ROWS) as i32;
    let ph = (row_h * rows + border * 2).min(max_work_h);
    let anchor_w = anchor.right.saturating_sub(anchor.left);
    let pw = anchor_w.max(scale_dpi(220, dpi)).min(max_work_w);
    let below_y = anchor.bottom.saturating_add(gap);
    let above_y = anchor.top.saturating_sub(gap).saturating_sub(ph);
    let raw_y = if below_y + ph <= work.bottom || above_y < work.top {
        below_y
    } else {
        above_y
    };
    let (x, y) = clamp_to_work(anchor.left, raw_y, pw, ph, work);
    (x, y, pw, ph, border, row_h)
}

/// 在屏幕坐标 `anchor` 矩形下方（空间不足时上方）弹出可滚动模型列表，返回选中项索引。
pub(crate) fn popup(owner: HWND, anchor: RECT, items: &[String], current: &str) -> Option<usize> {
    if owner.is_invalid() || items.is_empty() {
        return None;
    }
    if ACTIVE_PICKER.with(|slot| slot.borrow().is_some()) {
        return None;
    }
    let dpi = dpi_for_window(owner);
    let work = work_area_for_point(anchor.left, anchor.bottom);
    let (x, y, pw, ph, border, row_h) = compute_popup_rect(anchor, work, items.len(), dpi);
    let fonts = UiFonts::new(dpi);
    let brushes = UiBrushes::new();
    let body_font = fonts.body;
    // SAFETY: 所有 Win32 控件与 GDI 资源均在当前 UI 线程创建，并由 `PickerGuard` 成对销毁。
    unsafe {
        let inst: HINSTANCE = GetModuleHandleW(None).ok()?.into();
        if register_window_class(
            PICKER_CLASS,
            inst,
            WNDCLASS_STYLES(0),
            Some(picker_wndproc),
            HBRUSH::default(),
        )
        .is_err()
        {
            return None;
        }
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            PICKER_CLASS,
            PCWSTR::null(),
            WINDOW_STYLE(WS_POPUP.0 | WS_CLIPCHILDREN.0),
            x,
            y,
            pw,
            ph,
            Some(owner),
            None,
            Some(inst),
            None,
        )
        .ok()?;
        let _guard = PickerGuard {
            hwnd,
            _fonts: fonts,
            _brushes_backup: None,
        };
        apply_window_chrome(hwnd);
        let list_w = (pw - border * 2).max(1);
        let list_h = (ph - border * 2).max(1);
        let list = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            LIST_CLASS,
            PCWSTR::null(),
            WINDOW_STYLE(
                WS_CHILD.0
                    | WS_VISIBLE.0
                    | WS_VSCROLL.0
                    | LBS_NOTIFY as u32
                    | LBS_NOINTEGRALHEIGHT as u32,
            ),
            border,
            border,
            list_w,
            list_h,
            Some(hwnd),
            None,
            Some(inst),
            None,
        )
        .ok()?;
        set_child_font(list, body_font);
        theme::apply_control_theme(list);
        SendMessageW(
            list,
            LB_SETITEMHEIGHT,
            Some(WPARAM(0)),
            Some(LPARAM(row_h as isize)),
        );
        let target = current.trim();
        let mut selected: Option<usize> = None;
        for (idx, item) in items.iter().enumerate() {
            let wide = to_wide(item);
            SendMessageW(
                list,
                LB_ADDSTRING,
                None,
                Some(LPARAM(wide.as_ptr() as isize)),
            );
            if selected.is_none() && !target.is_empty() && item.trim() == target {
                selected = Some(idx);
            }
        }
        if let Some(idx) = selected {
            SendMessageW(list, LB_SETCURSEL, Some(WPARAM(idx)), None);
        }
        subclass_list(list);

        ACTIVE_PICKER.with(|slot| {
            *slot.borrow_mut() = Some(PickerState {
                hwnd,
                brushes,
                count: items.len(),
                picked: None,
                done: false,
                armed: false,
            });
        });

        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetFocus(Some(list));
        with_picker(|st| st.armed = true);

        let mut msg = MSG::default();
        while !ACTIVE_PICKER.with(|slot| slot.borrow().as_ref().is_none_or(|st| st.done)) {
            let ret = GetMessageW(&mut msg, None, 0, 0);
            if ret.0 == 0 {
                PostQuitMessage(msg.wParam.0 as i32);
                break;
            }
            if ret.0 < 0 {
                break;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        ACTIVE_PICKER.with(|slot| slot.borrow().as_ref().and_then(|st| st.picked))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn popup_rect_caps_height_and_flips_above_when_bottom_is_tight() {
        let work = RECT {
            left: 0,
            top: 0,
            right: 1280,
            bottom: 720,
        };
        let top_anchor = RECT {
            left: 100,
            top: 100,
            right: 360,
            bottom: 130,
        };
        let (_, y, pw, ph, _, _) = compute_popup_rect(top_anchor, work, 50, 96);
        assert_eq!(pw, 260);
        assert_eq!(ph, 24 * MAX_VISIBLE_ROWS as i32 + 4);
        assert_eq!(y, 132);

        let bottom_anchor = RECT {
            left: 100,
            top: 660,
            right: 300,
            bottom: 690,
        };
        let (_, y2, pw2, ph2, _, _) = compute_popup_rect(bottom_anchor, work, 3, 96);
        assert_eq!(pw2, 220);
        assert_eq!(ph2, 24 * 3 + 4);
        assert_eq!(y2, 660 - 2 - ph2);
    }
}
