//! 设置面板的自绘背景、焦点环更新、点击聚焦输入框与 `WM_DPICHANGED` 重排逻辑。

use whisker_render::ui::PanelSurface;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Gdi::InvalidateRect;
use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows::Win32::UI::WindowsAndMessaging::{
    GetDlgItem, SWP_NOACTIVATE, SWP_NOZORDER, SetWindowPos,
};

use crate::ui::{
    UiFonts, invalidate_logical, outer_size_for_client, paint_panel_bg, scale_dpi, theme,
};

use super::super::controls::{
    CARDS, DIVIDERS, FontHandles, INPUT_FRAMES, apply_layout, input_frame_for_mode,
    visible_input_frame,
};
use super::super::{CLIENT_H, CLIENT_W, RECT, WIN_EX_STYLE, WIN_STYLE, with_active};

pub(super) unsafe fn paint_dialog(hwnd: HWND) {
    let Some((dpi, focused_id, rem_mode)) = with_active(|s| (s.dpi, s.focused_id, s.rem_mode))
    else {
        return;
    };
    let inputs: Vec<_> = INPUT_FRAMES
        .iter()
        .filter(|&&(id, _)| visible_input_frame(id, rem_mode))
        .map(|&(id, r)| input_frame_for_mode(id, r, rem_mode).to_input(focused_id == id))
        .collect();
    let surface = PanelSurface {
        bg: theme::current().window_bg,
        cards: &CARDS,
        dividers: &DIVIDERS,
        inputs: &inputs,
    };
    unsafe { paint_panel_bg(hwnd, dpi, &surface) };
}

pub(super) unsafe fn handle_dpi_changed(hwnd: HWND, wparam: WPARAM, lparam: LPARAM) {
    let new_dpi = (wparam.0 & 0xFFFF).max(96) as i32;
    let suggested = unsafe { *(lparam.0 as *const RECT) };
    let next_fonts = UiFonts::new(new_dpi);
    let handles = FontHandles {
        body: next_fonts.body,
        semibold: next_fonts.semibold,
        section: next_fonts.section,
        caption: next_fonts.caption,
    };
    let Some((old_fonts, rem_mode)) = with_active(|s| {
        s.dpi = new_dpi;
        (std::mem::replace(&mut s.fonts, next_fonts), s.rem_mode)
    }) else {
        return;
    };
    // SAFETY: 新字体已存入 `DialogState`，所有子控件切换完成后再释放 `old_fonts`。
    unsafe { apply_layout(hwnd, new_dpi, handles, rem_mode) };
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

pub(super) fn update_focus_ring(hwnd: HWND, id: i32, gained: bool) {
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
        (prev != next).then_some((s.dpi, s.rem_mode, prev, next))
    })
    .flatten();
    if let Some((dpi, rem_mode, prev, next)) = changed {
        for target in [prev, next] {
            if let Some((_, base_r)) = INPUT_FRAMES.iter().find(|&&(fid, _)| fid == target) {
                let r = input_frame_for_mode(target, *base_r, rem_mode);
                unsafe { invalidate_logical(hwnd, dpi, r.x - 4, r.y - 4, r.w + 8, r.h + 8) };
            }
        }
    }
}

pub(super) unsafe fn focus_clicked_input(hwnd: HWND, lparam: LPARAM) {
    let px = (lparam.0 & 0xFFFF) as i16 as i32;
    let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
    let Some((dpi, rem_mode)) = with_active(|s| (s.dpi, s.rem_mode)) else {
        return;
    };
    for &(id, base_r) in &INPUT_FRAMES {
        if !visible_input_frame(id, rem_mode) {
            continue;
        }
        let r = input_frame_for_mode(id, base_r, rem_mode);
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
