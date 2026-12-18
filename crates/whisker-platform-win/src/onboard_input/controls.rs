//! 首次开箱输入浮窗的控件构建与 DPI 重排。

use whisker_render::ui::controls::ButtonKind;
use windows::Win32::Graphics::Gdi::HFONT;
use windows::Win32::UI::WindowsAndMessaging::SetWindowTextW;

use crate::ui::{
    ChildSpec, SurfaceRole, move_child, segmented, set_child_font, set_cue_banner, spawn_child,
    widgets::{self, WidgetKind},
};

use super::call_layout::{
    CALL_SEG, KEY_INPUT, NAME_IME_ANCHOR, NAME_OK_BTN, NAME_SKIP_BTN, Rect2, URL_INPUT,
    call_footer, model_row,
};
use super::note_layout::{NOTE_AGE_INPUT, NOTE_BREED_BTN, NOTE_SHUFFLE_BTN};
use super::*;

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
            ButtonKind::Primary,
        )
    };
}

pub(super) const fn model_cue_for_planet(sel: usize) -> &'static str {
    match sel {
        0 => "模型（默认 deepseek-flash）",
        1 => "模型（默认 glm-5.4）",
        _ => "模型名（例如 gpt-4o-mini）",
    }
}

pub(super) unsafe fn sync_model_buttons(
    pick_btn: HWND,
    fetch_btn: HWND,
    fetch_disabled: bool,
    loading: bool,
    has_models: bool,
) {
    if !fetch_btn.is_invalid() {
        let label = to_wide(if loading { "获取中…" } else { "获取" });
        unsafe {
            let _ = SetWindowTextW(fetch_btn, PCWSTR(label.as_ptr()));
            let _ = EnableWindow(fetch_btn, !fetch_disabled);
        }
    }
    if !pick_btn.is_invalid() {
        unsafe {
            let _ = EnableWindow(pick_btn, has_models && !loading);
        }
    }
}

unsafe fn build_call_children(win: &mut OnboardWindow, hinst: HINSTANCE) {
    // 第四幕标题与状态提示均直接绘于 WM_PAINT 磨砂画布，不创建原生 STATIC 以免出现不透明方块。
    win.planet_seg = unsafe {
        segmented::create_segmented(
            win.hwnd,
            hinst,
            (win.fonts.body, win.fonts.semibold),
            win.dpi,
            &segmented::SegmentedSpec {
                labels: &["DeepSeek", "智谱 GLM", "自定义"],
                selected: 0,
                bg: SurfaceRole::Window,
                x: CALL_SEG.x,
                y: CALL_SEG.y,
                w: CALL_SEG.w,
                h: CALL_SEG.h,
                id: ID_PLANET_SEG,
            },
        )
    };
    win.key_edit = unsafe {
        spawn_edit(
            win,
            hinst,
            KEY_INPUT,
            (ES_AUTOHSCROLL | ES_PASSWORD) as u32,
            ID_KEY_EDIT,
            "粘贴 API Key",
        )
    };
    win.url_edit = unsafe {
        spawn_edit(
            win,
            hinst,
            URL_INPUT,
            ES_AUTOHSCROLL as u32,
            ID_URL_EDIT,
            "接口地址（https://...）",
        )
    };
    let mrow = model_row(false);
    win.model_edit = unsafe {
        spawn_edit(
            win,
            hinst,
            mrow.input,
            ES_AUTOHSCROLL as u32,
            ID_MODEL_EDIT,
            model_cue_for_planet(0),
        )
    };
    win.model_pick_btn = unsafe {
        spawn_push_btn(
            win,
            hinst,
            "▾",
            mrow.pick_btn,
            ID_MODEL_PICK_BTN,
            ButtonKind::Secondary,
        )
    };
    win.model_fetch_btn = unsafe {
        spawn_push_btn(
            win,
            hinst,
            "获取",
            mrow.fetch_btn,
            ID_MODEL_FETCH_BTN,
            ButtonKind::Secondary,
        )
    };
    let footer = call_footer(false);
    win.console_btn = unsafe {
        spawn_owner_btn(
            win,
            hinst,
            "还没有 Key？",
            footer.console_link,
            ID_CONSOLE_BTN,
            win.fonts.body,
            WidgetKind::Link { bg: None },
        )
    };
    win.keep_btn = unsafe {
        spawn_push_btn(
            win,
            hinst,
            "先留着",
            footer.keep_btn,
            ID_CALL_KEEP,
            ButtonKind::Secondary,
        )
    };
    win.skip_btn = unsafe {
        spawn_push_btn(
            win,
            hinst,
            "以后再说",
            footer.skip_btn,
            IDCANCEL.0,
            ButtonKind::Secondary,
        )
    };
    win.call_btn = unsafe {
        spawn_push_btn(
            win,
            hinst,
            "呼叫",
            footer.call_btn,
            IDOK.0,
            ButtonKind::Primary,
        )
    };
    unsafe {
        let _ = ShowWindow(win.keep_btn, SW_HIDE);
        show_custom_fields(win.console_btn, win.url_edit, false);
        sync_model_buttons(win.model_pick_btn, win.model_fetch_btn, false, false, false);
    }
}

pub(super) unsafe fn show_custom_fields(console_btn: HWND, url_edit: HWND, show: bool) {
    let cmd = if show { SW_SHOWNORMAL } else { SW_HIDE };
    let _ = unsafe { ShowWindow(url_edit, cmd) };
    let _ = unsafe { ShowWindow(console_btn, if show { SW_HIDE } else { SW_SHOWNORMAL }) };
}

pub(super) struct ChildHandles {
    pub(super) kind: ActiveKind,
    pub(super) custom: bool,
    pub(super) note_breed_btn: HWND,
    pub(super) note_age_edit: HWND,
    pub(super) note_shuffle_btn: HWND,
    pub(super) name_edit: HWND,
    pub(super) name_ok: HWND,
    pub(super) name_skip: HWND,
    pub(super) planet_seg: HWND,
    pub(super) console_btn: HWND,
    pub(super) key_edit: HWND,
    pub(super) url_edit: HWND,
    pub(super) model_edit: HWND,
    pub(super) model_pick_btn: HWND,
    pub(super) model_fetch_btn: HWND,
    pub(super) call_btn: HWND,
    pub(super) keep_btn: HWND,
    pub(super) skip_btn: HWND,
}

pub(super) fn snapshot_handles(w: &OnboardWindow) -> ChildHandles {
    ChildHandles {
        kind: w.kind,
        custom: w.custom,
        note_breed_btn: w.note_breed_btn,
        note_age_edit: w.note_age_edit,
        note_shuffle_btn: w.note_shuffle_btn,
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

pub(super) unsafe fn apply_layout(h: &ChildHandles, dpi: i32, fonts: Option<FontHandles>) {
    let body = fonts.map(|f| f.body);
    let semi = fonts.map(|f| f.semibold);
    unsafe {
        match h.kind {
            ActiveKind::Package => {
                place(h.note_breed_btn, dpi, NOTE_BREED_BTN, body);
                place(h.note_age_edit, dpi, NOTE_AGE_INPUT.edit_inner(), body);
                place(h.note_shuffle_btn, dpi, NOTE_SHUFFLE_BTN, semi);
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
