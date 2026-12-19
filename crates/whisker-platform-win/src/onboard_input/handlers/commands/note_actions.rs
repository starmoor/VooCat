//! 首次开箱档案幕的品种选择弹窗与月龄编辑交互。

use windows::Win32::Foundation::POINT;
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::UI::WindowsAndMessaging::SetWindowTextW;

use whisker_core::stats::BREEDS;

use crate::ui::model_picker;

use super::super::super::note_layout::{
    NOTE_BREED_BTN, breed_button_label, format_age_tenths, parse_age_tenths,
    parse_age_tenths_clamped,
};
use super::super::super::*;
use super::{get_text, push_action};

pub(super) fn handle_pick_breed(hwnd: HWND) {
    let snap =
        with_window(|w| (w.kind == ActiveKind::Package).then_some((w.dpi, w.note_breed_idx)))
            .flatten();
    let Some((dpi, cur_idx)) = snap else {
        return;
    };
    let mut tl = POINT {
        x: scale_dpi(NOTE_BREED_BTN.x, dpi),
        y: scale_dpi(NOTE_BREED_BTN.y, dpi),
    };
    let mut br = POINT {
        x: scale_dpi(NOTE_BREED_BTN.x + NOTE_BREED_BTN.w, dpi),
        y: scale_dpi(NOTE_BREED_BTN.y + NOTE_BREED_BTN.h, dpi),
    };
    // SAFETY: `hwnd` 为当前 UI 线程有效浮窗句柄。
    unsafe {
        let _ = ClientToScreen(hwnd, &mut tl);
        let _ = ClientToScreen(hwnd, &mut br);
    }
    let anchor = RECT {
        left: tl.x,
        top: tl.y,
        right: br.x,
        bottom: br.y,
    };
    let labels: Vec<String> = BREEDS.iter().map(|b| b.short_label().to_string()).collect();
    let current = labels.get(cur_idx).map(String::as_str).unwrap_or("");
    if let Some(idx) = model_picker::popup(hwnd, anchor, &labels, current)
        && let Some(breed) = BREEDS.get(idx).copied()
    {
        let btn_text = breed_button_label(breed.short_label(), idx);
        // 模态弹窗期间窗口可能已切幕、销毁或同步新月龄，返回后重新校验阶段并读取最新按钮句柄与月龄。
        let applied = with_window_mut(|w| {
            if w.kind != ActiveKind::Package {
                return None;
            }
            w.note_breed_idx = idx;
            w.note_breed_label.clone_from(&btn_text);
            Some((w.note_breed_btn, w.note_age_tenths))
        })
        .flatten();
        let Some((btn, age_tenths)) = applied else {
            return;
        };
        if !btn.is_invalid() {
            let wide = to_wide(&btn_text);
            // SAFETY: `with_window_mut` 已返回，调用 Win32 前 `RefCell` 借用已释放；`btn` 为当前 `Package` 幕最新句柄。
            unsafe {
                let _ = SetWindowTextW(btn, PCWSTR(wide.as_ptr()));
                let _ = InvalidateRect(Some(btn), None, false);
            }
        }
        push_action(OnboardUiAction::NoteSet {
            breed: breed.as_str().to_string(),
            age_tenths,
        });
    }
}

pub(super) fn handle_note_age_change() {
    let snap = with_window(|w| {
        (w.kind == ActiveKind::Package && !w.note_syncing_age).then_some((
            w.note_age_edit,
            w.note_breed_idx,
            w.note_age_tenths,
        ))
    })
    .flatten();
    let Some((edit, breed_idx, cur_tenths)) = snap else {
        return;
    };
    if edit.is_invalid() {
        return;
    }
    let text = get_text(edit);
    if let Some(tenths) = parse_age_tenths(&text)
        && tenths != cur_tenths
    {
        let _ = with_window_mut(|w| w.note_age_tenths = tenths);
        let breed = BREEDS.get(breed_idx).copied().unwrap_or_default();
        push_action(OnboardUiAction::NoteSet {
            breed: breed.as_str().to_string(),
            age_tenths: tenths,
        });
    }
}

pub(super) fn handle_note_age_blur() {
    let snap = with_window(|w| {
        (w.kind == ActiveKind::Package && !w.note_syncing_age).then_some((
            w.note_age_edit,
            w.note_breed_idx,
            w.note_age_tenths,
        ))
    })
    .flatten();
    let Some((edit, breed_idx, cur_tenths)) = snap else {
        return;
    };
    if edit.is_invalid() {
        return;
    }
    let text = get_text(edit);
    let target = parse_age_tenths_clamped(&text).unwrap_or(cur_tenths);
    if target != cur_tenths {
        let _ = with_window_mut(|w| w.note_age_tenths = target);
        let breed = BREEDS.get(breed_idx).copied().unwrap_or_default();
        push_action(OnboardUiAction::NoteSet {
            breed: breed.as_str().to_string(),
            age_tenths: target,
        });
    }
    let formatted = format_age_tenths(target);
    if text.trim() != formatted {
        set_note_age_text(edit, &formatted);
    }
}
