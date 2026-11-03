//! 首次开箱输入浮窗的控件构建与 DPI 重排。

use whisker_render::ui::controls::ButtonKind;
use windows::Win32::Graphics::Gdi::HFONT;

use crate::ui::{
    ChildSpec, SurfaceRole, move_child, segmented, set_child_font, set_cue_banner, spawn_child,
    widgets::{self, WidgetKind},
};

use super::call_layout::{
    CALL_SEG, CALL_SUBTITLE, CALL_TITLE, CONSOLE_LINK, KEY_INPUT, KEY_LABEL, MODEL_INPUT,
    MODEL_LABEL, NAME_HINT_RECT, NAME_IME_ANCHOR, NAME_OK_BTN, NAME_SKIP_BTN, Rect2, URL_INPUT,
    URL_LABEL, call_footer,
};
use super::*;

/// `OnboardWindow` 字体句柄的轻量快照，便于先写入状态再重排子控件。
#[derive(Clone, Copy)]
pub(super) struct FontHandles {
    pub(super) title: HFONT,
    pub(super) body: HFONT,
    pub(super) semibold: HFONT,
    pub(super) caption: HFONT,
}

unsafe fn spawn_label(
    win: &OnboardWindow,
    hinst: HINSTANCE,
    font: HFONT,
    text: &str,
    r: Rect2,
) -> HWND {
    let spec = ChildSpec {
        class: "STATIC",
        text,
        style: WINDOW_STYLE(WS_CHILD.0 | WS_VISIBLE.0),
        x: r.x,
        y: r.y,
        w: r.w,
        h: r.h,
        id: 0,
    };
    unsafe { spawn_child(win.hwnd, hinst, font, win.dpi, &spec) }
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
            WidgetKind::Push {
                kind,
                bg: SurfaceRole::Window,
            },
        )
    }
}

pub(super) unsafe fn build_children(win: &mut OnboardWindow, hinst: HINSTANCE) {
    match win.kind {
        ActiveKind::Nameplate => {
            win.last_hint = "点铭牌开始刻".to_string();
            win.hint_label =
                unsafe { spawn_label(win, hinst, win.fonts.caption, "", NAME_HINT_RECT) };
            unsafe {
                let _ = ShowWindow(win.hint_label, SW_HIDE);
            }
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

unsafe fn build_call_children(win: &mut OnboardWindow, hinst: HINSTANCE) {
    let body = win.fonts.body;
    win.title_label = unsafe {
        spawn_label(
            win,
            hinst,
            win.title_font.0,
            "呼叫喵星，接通大模型。",
            CALL_TITLE,
        )
    };
    win.subtitle_label = unsafe {
        spawn_label(
            win,
            hinst,
            body,
            "填写 API Key 开启智能聊天，也可以先跳过稍后再配。",
            CALL_SUBTITLE,
        )
    };
    win.planet_seg = unsafe {
        segmented::create_segmented(
            win.hwnd,
            hinst,
            (win.fonts.body, win.fonts.semibold),
            win.dpi,
            &segmented::SegmentedSpec {
                labels: &["智谱 GLM", "DeepSeek", "自定义"],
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
    win.key_label = unsafe { spawn_label(win, hinst, body, "暗号", KEY_LABEL) };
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
    win.url_label = unsafe { spawn_label(win, hinst, body, "地址", URL_LABEL) };
    win.url_edit = unsafe {
        spawn_edit(
            win,
            hinst,
            URL_INPUT,
            ES_AUTOHSCROLL as u32,
            ID_URL_EDIT,
            "https://...",
        )
    };
    win.model_label = unsafe { spawn_label(win, hinst, body, "模型", MODEL_LABEL) };
    win.model_edit = unsafe {
        spawn_edit(
            win,
            hinst,
            MODEL_INPUT,
            ES_AUTOHSCROLL as u32,
            ID_MODEL_EDIT,
            "例如：gpt-4o-mini",
        )
    };
    let footer = call_footer(false);
    win.console_btn = unsafe {
        spawn_owner_btn(
            win,
            hinst,
            "还没有 Key？前往控制台获取…",
            CONSOLE_LINK,
            ID_CONSOLE_BTN,
            win.fonts.body,
            WidgetKind::Link {
                bg: SurfaceRole::Window,
            },
        )
    };
    win.hint_label = unsafe { spawn_label(win, hinst, win.fonts.caption, "", footer.hint) };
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
        show_custom_fields(
            win.console_btn,
            [win.url_label, win.url_edit, win.model_label, win.model_edit],
            false,
        );
    }
}

pub(super) unsafe fn show_custom_fields(console_btn: HWND, fields: [HWND; 4], show: bool) {
    let cmd = if show { SW_SHOWNORMAL } else { SW_HIDE };
    for h in fields {
        let _ = unsafe { ShowWindow(h, cmd) };
    }
    let _ = unsafe { ShowWindow(console_btn, if show { SW_HIDE } else { SW_SHOWNORMAL }) };
}

pub(super) struct ChildHandles {
    pub(super) kind: ActiveKind,
    pub(super) custom: bool,
    pub(super) hint_label: HWND,
    pub(super) name_edit: HWND,
    pub(super) name_ok: HWND,
    pub(super) name_skip: HWND,
    pub(super) title_label: HWND,
    pub(super) subtitle_label: HWND,
    pub(super) planet_seg: HWND,
    pub(super) console_btn: HWND,
    pub(super) key_label: HWND,
    pub(super) key_edit: HWND,
    pub(super) url_label: HWND,
    pub(super) url_edit: HWND,
    pub(super) model_label: HWND,
    pub(super) model_edit: HWND,
    pub(super) call_btn: HWND,
    pub(super) keep_btn: HWND,
    pub(super) skip_btn: HWND,
}

pub(super) fn snapshot_handles(w: &OnboardWindow) -> ChildHandles {
    ChildHandles {
        kind: w.kind,
        custom: w.custom,
        hint_label: w.hint_label,
        name_edit: w.name_edit,
        name_ok: w.name_ok,
        name_skip: w.name_skip,
        title_label: w.title_label,
        subtitle_label: w.subtitle_label,
        planet_seg: w.planet_seg,
        console_btn: w.console_btn,
        key_label: w.key_label,
        key_edit: w.key_edit,
        url_label: w.url_label,
        url_edit: w.url_edit,
        model_label: w.model_label,
        model_edit: w.model_edit,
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
    let title = fonts.map(|f| f.title);
    let body = fonts.map(|f| f.body);
    let semi = fonts.map(|f| f.semibold);
    let cap = fonts.map(|f| f.caption);
    unsafe {
        match h.kind {
            ActiveKind::Nameplate => {
                place(h.hint_label, dpi, NAME_HINT_RECT, cap);
                place(h.name_edit, dpi, NAME_IME_ANCHOR, body);
                place(h.name_skip, dpi, NAME_SKIP_BTN, semi);
                place(h.name_ok, dpi, NAME_OK_BTN, semi);
            }
            ActiveKind::Call => {
                place(h.title_label, dpi, CALL_TITLE, title);
                place(h.subtitle_label, dpi, CALL_SUBTITLE, body);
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
                place(h.key_label, dpi, KEY_LABEL, body);
                place(h.key_edit, dpi, KEY_INPUT.edit_inner(), body);
                place(h.url_label, dpi, URL_LABEL, body);
                place(h.url_edit, dpi, URL_INPUT.edit_inner(), body);
                place(h.model_label, dpi, MODEL_LABEL, body);
                place(h.model_edit, dpi, MODEL_INPUT.edit_inner(), body);
                let footer = call_footer(h.custom);
                place(h.console_btn, dpi, CONSOLE_LINK, body);
                place(h.hint_label, dpi, footer.hint, cap);
                place(h.keep_btn, dpi, footer.keep_btn, body);
                place(h.skip_btn, dpi, footer.skip_btn, body);
                place(h.call_btn, dpi, footer.call_btn, semi);
            }
        }
    }
}

pub(super) fn set_text(hwnd: HWND, text: &str) {
    if hwnd.is_invalid() {
        return;
    }
    let wide = to_wide(text);
    // SAFETY: 控件句柄有效，wide 以 0 结尾。
    unsafe {
        let _ = SetWindowTextW(hwnd, PCWSTR(wide.as_ptr()));
    }
}
