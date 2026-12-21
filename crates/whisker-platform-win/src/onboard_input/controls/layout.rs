//! 首次开箱输入浮窗的子控件句柄快照与 DPI 重排布局。

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Gdi::HFONT;

use crate::ui::{move_child, segmented, set_child_font};

use super::super::call_layout::{
    CALL_SEG, KEY_INPUT, NAME_IME_ANCHOR, NAME_OK_BTN, NAME_SKIP_BTN, Rect2, URL_INPUT,
    call_footer, model_row,
};
use super::super::note_layout::{
    NOTE_AGE_INPUT, NOTE_BREED_BTN, NOTE_CONFIRM_BTN, NOTE_SHUFFLE_BTN,
};
use super::super::{ActiveKind, OnboardWindow};
use super::FontHandles;

pub(in crate::onboard_input) struct ChildHandles {
    pub(in crate::onboard_input) kind: ActiveKind,
    pub(in crate::onboard_input) custom: bool,
    pub(in crate::onboard_input) note_breed_btn: HWND,
    pub(in crate::onboard_input) note_age_edit: HWND,
    pub(in crate::onboard_input) note_shuffle_btn: HWND,
    pub(in crate::onboard_input) note_confirm_btn: HWND,
    pub(in crate::onboard_input) name_edit: HWND,
    pub(in crate::onboard_input) name_ok: HWND,
    pub(in crate::onboard_input) name_skip: HWND,
    pub(in crate::onboard_input) planet_seg: HWND,
    pub(in crate::onboard_input) console_btn: HWND,
    pub(in crate::onboard_input) key_edit: HWND,
    pub(in crate::onboard_input) url_edit: HWND,
    pub(in crate::onboard_input) model_edit: HWND,
    pub(in crate::onboard_input) model_pick_btn: HWND,
    pub(in crate::onboard_input) model_fetch_btn: HWND,
    pub(in crate::onboard_input) call_btn: HWND,
    pub(in crate::onboard_input) keep_btn: HWND,
    pub(in crate::onboard_input) skip_btn: HWND,
}

pub(in crate::onboard_input) fn snapshot_handles(w: &OnboardWindow) -> ChildHandles {
    ChildHandles {
        kind: w.kind,
        custom: w.custom,
        note_breed_btn: w.note_breed_btn,
        note_age_edit: w.note_age_edit,
        note_shuffle_btn: w.note_shuffle_btn,
        note_confirm_btn: w.note_confirm_btn,
        name_edit: w.name_edit,
        name_ok: w.name_ok,
        name_skip: w.name_skip,
        planet_seg: w.planet_seg,
        console_btn: w.console_btn,
        key_edit: w.key_edit,
        url_edit: w.url_edit,
        model_edit: w.model_edit,
        model_pick_btn: w.model_pick_btn,
        model_fetch_btn: w.model_fetch_btn,
        call_btn: w.call_btn,
        keep_btn: w.keep_btn,
        skip_btn: w.skip_btn,
    }
}

unsafe fn place(h: HWND, dpi: i32, r: Rect2, font: Option<HFONT>) {
    unsafe {
        if let Some(f) = font {
            set_child_font(h, f);
        }
        move_child(h, dpi, r.x, r.y, r.w, r.h);
    }
}

pub(in crate::onboard_input) unsafe fn apply_layout(
    h: &ChildHandles,
    dpi: i32,
    fonts: Option<FontHandles>,
) {
    let body = fonts.map(|f| f.body);
    let semi = fonts.map(|f| f.semibold);
    unsafe {
        match h.kind {
            ActiveKind::Package => {
                place(h.note_breed_btn, dpi, NOTE_BREED_BTN, body);
                place(h.note_age_edit, dpi, NOTE_AGE_INPUT.edit_inner(), body);
                place(h.note_shuffle_btn, dpi, NOTE_SHUFFLE_BTN, body);
                place(h.note_confirm_btn, dpi, NOTE_CONFIRM_BTN, semi);
            }
            ActiveKind::Nameplate => {
                place(h.name_edit, dpi, NAME_IME_ANCHOR, body);
                place(h.name_skip, dpi, NAME_SKIP_BTN, semi);
                place(h.name_ok, dpi, NAME_OK_BTN, semi);
            }
            ActiveKind::Call => {
                if let Some(f) = fonts {
                    segmented::update_style(h.planet_seg, (f.body, f.semibold), dpi);
                }
                move_child(
                    h.planet_seg,
                    dpi,
                    CALL_SEG.x,
                    CALL_SEG.y,
                    CALL_SEG.w,
                    CALL_SEG.h,
                );
                place(h.key_edit, dpi, KEY_INPUT.edit_inner(), body);
                place(h.url_edit, dpi, URL_INPUT.edit_inner(), body);
                let mrow = model_row(h.custom);
                place(h.model_edit, dpi, mrow.input.edit_inner(), body);
                place(h.model_pick_btn, dpi, mrow.pick_btn, body);
                place(h.model_fetch_btn, dpi, mrow.fetch_btn, body);
                let footer = call_footer(h.custom);
                place(h.console_btn, dpi, footer.console_link, body);
                place(h.keep_btn, dpi, footer.keep_btn, body);
                place(h.skip_btn, dpi, footer.skip_btn, body);
                place(h.call_btn, dpi, footer.call_btn, semi);
            }
        }
    }
}
