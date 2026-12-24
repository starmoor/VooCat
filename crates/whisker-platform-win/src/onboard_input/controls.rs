//! 首次开箱输入浮窗的控件构建与 DPI 重排。
//! 子模块导航：第四幕呼叫控件构建与状态同步 `call`，控件句柄快照与 DPI 重排 `layout`。

use whisker_render::ui::controls::ButtonKind;
use windows::Win32::Graphics::Gdi::HFONT;

use crate::ui::{
    ChildSpec, acrylic_child, set_cue_banner, spawn_child,
    widgets::{self, WidgetKind},
};

use super::call_layout::{NAME_IME_ANCHOR, NAME_OK_BTN, NAME_SKIP_BTN, Rect2};
use super::note_layout::{NOTE_AGE_INPUT, NOTE_BREED_BTN, NOTE_CONFIRM_BTN, NOTE_SHUFFLE_BTN};
use super::*;

mod call;
mod layout;
use call::build_call_children;
pub(super) use call::{model_cue_for_planet, show_custom_fields, sync_model_buttons};
pub(super) use layout::{apply_layout, snapshot_handles};

/// `OnboardWindow` 字体句柄的轻量快照，便于先写入状态再重排子控件。
#[derive(Clone, Copy)]
pub(super) struct FontHandles {
    pub(super) body: HFONT,
    pub(super) semibold: HFONT,
}

unsafe fn spawn_edit(
    win: &OnboardWindow,
    hinst: HINSTANCE,
    frame: Rect2,
    extra: u32,
    id: i32,
    cue: &str,
) -> HWND {
    let in_r = frame.edit_inner();
    let spec = ChildSpec {
        class: "EDIT",
        text: "",
        style: WINDOW_STYLE(WS_CHILD.0 | WS_VISIBLE.0 | WS_TABSTOP.0 | extra),
        x: in_r.x,
        y: in_r.y,
        w: in_r.w,
        h: in_r.h,
        id,
    };
    let h = unsafe { spawn_child(win.hwnd, hinst, win.fonts.body, win.dpi, &spec) };
    if !cue.is_empty() {
        unsafe { set_cue_banner(h, cue) };
    }
    if win.acrylic {
        unsafe { acrylic_child::attach_acrylic_opaque(h) };
    }
    h
}

unsafe fn spawn_owner_btn(
    win: &OnboardWindow,
    hinst: HINSTANCE,
    text: &str,
    r: Rect2,
    id: i32,
    font: HFONT,
    kind: WidgetKind,
) -> HWND {
    let spec = ChildSpec {
        class: "BUTTON",
        text,
        style: WINDOW_STYLE(WS_CHILD.0 | WS_VISIBLE.0 | WS_TABSTOP.0 | BS_OWNERDRAW as u32),
        x: r.x,
        y: r.y,
        w: r.w,
        h: r.h,
        id,
    };
    let h = unsafe { spawn_child(win.hwnd, hinst, font, win.dpi, &spec) };
    unsafe {
        widgets::attach_widget(h, kind, false);
    }
    h
}

unsafe fn spawn_push_btn(
    win: &OnboardWindow,
    hinst: HINSTANCE,
    text: &str,
    r: Rect2,
    id: i32,
    kind: ButtonKind,
) -> HWND {
    let font = if matches!(kind, ButtonKind::Primary) {
        win.fonts.semibold
    } else {
        win.fonts.body
    };
    unsafe {
        spawn_owner_btn(
            win,
            hinst,
            text,
            r,
            id,
            font,
            WidgetKind::FrostedPush { kind },
        )
    }
}

pub(super) unsafe fn build_children(win: &mut OnboardWindow, hinst: HINSTANCE) {
    match win.kind {
        ActiveKind::Package => unsafe { build_note_children(win, hinst) },
        ActiveKind::Nameplate => {
            // 第三幕仅保留隐形 IME 焦点层与底部双卡通贴纸按钮，绝不创建下方方形原生提示框。
            let ime_spec = ChildSpec {
                class: "EDIT",
                text: "",
                style: WINDOW_STYLE(
                    WS_CHILD.0 | WS_VISIBLE.0 | WS_TABSTOP.0 | ES_AUTOHSCROLL as u32,
                ),
                x: NAME_IME_ANCHOR.x,
                y: NAME_IME_ANCHOR.y,
                w: NAME_IME_ANCHOR.w,
                h: NAME_IME_ANCHOR.h,
                id: ID_NAME_EDIT,
            };
            win.name_edit =
                unsafe { spawn_child(win.hwnd, hinst, win.fonts.body, win.dpi, &ime_spec) };
            unsafe {
                handlers::subclass_name_edit(win.name_edit);
            }
            win.name_skip = unsafe {
                spawn_owner_btn(
                    win,
                    hinst,
                    "先不取名",
                    NAME_SKIP_BTN,
                    IDCANCEL.0,
                    win.fonts.semibold,
                    WidgetKind::Cartoon {
                        primary: false,
                        color_key: NAMEPLATE_COLOR_KEY_RGBA,
                    },
                )
            };
            win.name_ok = unsafe {
                spawn_owner_btn(
                    win,
                    hinst,
                    "就是它",
                    NAME_OK_BTN,
                    IDOK.0,
                    win.fonts.semibold,
                    WidgetKind::Cartoon {
                        primary: true,
                        color_key: NAMEPLATE_COLOR_KEY_RGBA,
                    },
                )
            };
        }
        ActiveKind::Call => unsafe { build_call_children(win, hinst) },
    }
}

unsafe fn build_note_children(win: &mut OnboardWindow, hinst: HINSTANCE) {
    win.note_breed_btn = unsafe {
        spawn_push_btn(
            win,
            hinst,
            "橘猫 ▾",
            NOTE_BREED_BTN,
            ID_NOTE_BREED_BTN,
            ButtonKind::Secondary,
        )
    };
    win.note_age_edit = unsafe {
        spawn_edit(
            win,
            hinst,
            NOTE_AGE_INPUT,
            ES_AUTOHSCROLL as u32,
            ID_NOTE_AGE_EDIT,
            "2–360",
        )
    };
    win.note_shuffle_btn = unsafe {
        spawn_push_btn(
            win,
            hinst,
            "换一张",
            NOTE_SHUFFLE_BTN,
            ID_NOTE_SHUFFLE_BTN,
            ButtonKind::Secondary,
        )
    };
    win.note_confirm_btn = unsafe {
        spawn_push_btn(
            win,
            hinst,
            "确认",
            NOTE_CONFIRM_BTN,
            ID_NOTE_CONFIRM_BTN,
            ButtonKind::Primary,
        )
    };
}
