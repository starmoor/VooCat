//! 「我的猫咪」档案窗口的绘制、控件交互、记忆增删、保存校验与 DPI 重排处理。

use whisker_core::stats::{BREEDS, Breed};
use whisker_platform::pet_profile::{
    format_age_with_stage, parse_age_months, validate_profile_patch,
};
use whisker_render::ui::PanelSurface;
use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::InvalidateRect;
use windows::Win32::UI::WindowsAndMessaging::{
    GetDlgItem, SWP_NOACTIVATE, SWP_NOZORDER, SendMessageW, SetWindowPos, SetWindowTextW,
};
use windows::core::PCWSTR;

use crate::{
    to_wide,
    ui::{UiFonts, apply_fonts_to_tree, invalidate_logical, paint_panel_bg, segmented, theme},
};

use super::avatar;
use super::layout::{
    CARDS, DIVIDERS, ID_AGE_EDIT, ID_BREED_COMBO, ID_HERO_TITLE, ID_HINT_LABEL, ID_MEM_COUNT,
    ID_MEM_INPUT, ID_MEM_LIST, ID_NAME_EDIT, ID_SEG_CHAT, ID_SEG_CLING, ID_SEG_TSUN,
    ID_STAGE_LABEL, INPUT_FRAMES, LB_ADDSTRING, LB_DELETESTRING, LB_GETCURSEL, LB_SETCURSEL,
    R_AVATAR, apply_layout, format_hero_title, format_memory_count,
};
use super::personality::resolve_tier_value;
use super::{CB_GETCURSEL, with_active};

pub(super) unsafe fn paint_profile_window(hwnd: HWND, dpi: i32, focused: i32, breed: Breed) {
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
    unsafe {
        paint_panel_bg(hwnd, dpi, &surface, |frame, scale, t| {
            avatar::overlay_cat_avatar(frame, scale, t, breed);
        });
    }
}

pub(super) unsafe fn set_hint(hwnd: HWND, text: &str, is_error: bool) {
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

pub(super) unsafe fn refresh_hero_header(hwnd: HWND) {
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
    let breed = with_active(|s| s.selected_breed).unwrap_or(BREEDS[0]);
    let age = parse_age_months(&raw_age).unwrap_or(12.0);
    if let Ok(lbl) = unsafe { GetDlgItem(Some(hwnd), ID_HERO_TITLE) } {
        let text = format_hero_title(&raw_name, breed, age);
        let wide = to_wide(&text);
        unsafe {
            let _ = SetWindowTextW(lbl, PCWSTR(wide.as_ptr()));
            let _ = InvalidateRect(Some(lbl), None, true);
        }
    }
}

pub(super) unsafe fn handle_breed_changed(hwnd: HWND) {
    let idx = unsafe {
        GetDlgItem(Some(hwnd), ID_BREED_COMBO)
            .map(|h| SendMessageW(h, CB_GETCURSEL, Some(WPARAM(0)), Some(LPARAM(0))).0)
            .unwrap_or(0)
            .max(0) as usize
    };
    let breed = BREEDS.get(idx).copied().unwrap_or(BREEDS[0]);
    let dpi = with_active(|s| {
        s.selected_breed = breed;
        s.dpi
    })
    .unwrap_or(96);
    unsafe {
        refresh_hero_header(hwnd);
        invalidate_logical(
            hwnd,
            dpi,
            R_AVATAR.x - 2,
            R_AVATAR.y - 2,
            R_AVATAR.w + 4,
            R_AVATAR.h + 4,
        );
    }
}

pub(super) unsafe fn handle_add_memory(hwnd: HWND) {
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

pub(super) unsafe fn handle_remove_memory(hwnd: HWND) {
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

pub(super) unsafe fn refresh_stage_preview(hwnd: HWND) {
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
    unsafe { refresh_hero_header(hwnd) };
}

unsafe fn read_seg(hwnd: HWND, id: i32) -> usize {
    unsafe { GetDlgItem(Some(hwnd), id).map_or(1, |h| segmented::get_sel(h)) }
}

pub(super) unsafe fn handle_save(hwnd: HWND) {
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
    let (init_c, init_t, init_ch) = with_active(|s| s.initial_traits).unwrap_or((50, 50, 50));
    let cling = resolve_tier_value(init_c, unsafe { read_seg(hwnd, ID_SEG_CLING) });
    let tsun = resolve_tier_value(init_t, unsafe { read_seg(hwnd, ID_SEG_TSUN) });
    let chat = resolve_tier_value(init_ch, unsafe { read_seg(hwnd, ID_SEG_CHAT) });
    let (add_memories, remove_memories) = with_active(|s| s.memories.edits()).unwrap_or_default();
    match validate_profile_patch(
        &raw_name,
        breed_idx,
        &raw_age,
        &cling.to_string(),
        &tsun.to_string(),
        &chat.to_string(),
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

pub(super) unsafe fn handle_dpi_changed(hwnd: HWND, wparam: WPARAM, lparam: LPARAM) {
    let new_dpi = ((wparam.0 & 0xFFFF) as i32).max(96);
    let suggested = unsafe { &*(lparam.0 as *const RECT) };
    let swap = with_active(|s| {
        s.dpi = new_dpi;
        let old_h = s.fonts.handles();
        let next = UiFonts::new(new_dpi);
        let new_h = next.handles();
        let pair = (next.body, next.semibold);
        (std::mem::replace(&mut s.fonts, next), old_h, new_h, pair)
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
        if let Some((old_fonts, old_h, new_h, pair)) = swap {
            apply_fonts_to_tree(hwnd, old_h, new_h, new_dpi);
            apply_layout(hwnd, new_dpi, pair);
            drop(old_fonts);
        }
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
}
