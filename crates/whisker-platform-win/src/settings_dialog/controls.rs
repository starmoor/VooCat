//! 设置面板的 macOS 15 分组卡片布局、控件创建与 `WM_DPICHANGED` 重排表。
//! 子模块导航：DPI 重排表与布局测试 `layout`，分组卡片控件填充 `populate`。

use whisker_render::ui::{
    CardSpec, DividerSpec, InputSpec,
    controls::{ButtonKind, ToggleAlign},
};
use windows::Win32::Graphics::Gdi::HFONT;

use crate::ui::{
    ChildSpec, SurfaceRole, set_cue_banner, spawn_child,
    widgets::{self, WidgetKind},
};

use super::*;

mod layout;
mod populate;
pub(in crate::settings_dialog) use layout::apply_layout;
pub(in crate::settings_dialog) use populate::populate_controls;

pub(super) const CLIENT_W: i32 = 924;
pub(super) const CLIENT_H: i32 = 788;

pub(super) const SS_NOPREFIX_VAL: u32 = 0x0080;
pub(super) const SS_ENDELLIPSIS_VAL: u32 = 0x4000;
const ES_READONLY_VAL: u32 = 0x0800;

/// `DialogState` 中字体句柄的轻量借用快照，避免创建控件时持有 `RefCell` 借用。
#[derive(Clone, Copy)]
pub(super) struct FontHandles {
    pub(super) body: HFONT,
    pub(super) semibold: HFONT,
    pub(super) section: HFONT,
    pub(super) caption: HFONT,
}

#[derive(Clone, Copy)]
pub(super) struct BoxRect {
    pub(super) x: i32,
    pub(super) y: i32,
    pub(super) w: i32,
    pub(super) h: i32,
}

impl BoxRect {
    const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }

    pub(super) const fn edit_inner(self) -> Self {
        Self::new(self.x + 7, self.y + 5, self.w - 14, self.h - 10)
    }

    const fn list_inner(self) -> Self {
        Self::new(self.x + 4, self.y + 4, self.w - 8, self.h - 8)
    }

    pub(super) const fn to_input(self, focused: bool) -> InputSpec {
        InputSpec::new(
            self.x as f32,
            self.y as f32,
            self.w as f32,
            self.h as f32,
            focused,
            true,
        )
    }
}

pub(super) const CARDS: [CardSpec; 6] = [
    CardSpec::new(16.0, 30.0, 516.0, 134.0),
    CardSpec::new(16.0, 194.0, 516.0, 184.0),
    CardSpec::new(16.0, 408.0, 516.0, 148.0),
    CardSpec::new(16.0, 586.0, 516.0, 144.0),
    CardSpec::new(548.0, 30.0, 360.0, 412.0),
    CardSpec::new(548.0, 472.0, 360.0, 258.0),
];

const fn div(x0: f32, x1: f32, y: f32) -> DividerSpec {
    DividerSpec { x0, x1, y }
}

pub(super) const fn br(x: i32, y: i32, w: i32, h: i32) -> BoxRect {
    BoxRect::new(x, y, w, h)
}

pub(super) const DIVIDERS: [DividerSpec; 6] = [
    div(30.0, 518.0, 67.0),
    div(30.0, 518.0, 122.0),
    div(30.0, 518.0, 240.0),
    div(30.0, 518.0, 282.0),
    div(30.0, 518.0, 318.0),
    div(16.0, 908.0, 740.0),
];

pub(super) const R_MODEL: BoxRect = br(90, 72, 318, 28);
pub(super) const R_MODEL_PICK: BoxRect = br(414, 72, 28, 28);
const R_BASE_URL: BoxRect = br(90, 128, 184, 28);
const R_KEY: BoxRect = br(348, 128, 170, 28);
const R_VOLUME: BoxRect = br(116, 204, 60, 28);
const R_DATA_DIR: BoxRect = br(94, 324, 244, 28);
pub(super) const R_REM_LIST: BoxRect = br(30, 418, 394, 58);
pub(super) const R_REM_DEL: BoxRect = br(434, 418, 84, 26);
pub(super) const R_REM_TOGGLE: BoxRect = br(434, 448, 84, 26);
pub(super) const R_REM_PRUNE: BoxRect = br(426, 381, 92, 24);
pub(super) const R_REM_HINT: BoxRect = br(278, 488, 240, 18);
pub(super) const R_REM_TEXT: BoxRect = br(30, 518, 204, 28);
pub(super) const R_REM_EVERY: BoxRect = br(258, 518, 46, 28);
pub(super) const R_REM_WINDOW: BoxRect = br(328, 518, 96, 28);
pub(super) const R_REM_AT: BoxRect = br(240, 518, 184, 28);
pub(super) const R_REM_AT_DAILY: BoxRect = br(240, 518, 72, 28);
pub(super) const R_REM_DAYS: BoxRect = br(318, 518, 106, 28);
pub(super) const R_INST_LIST: BoxRect = br(30, 596, 394, 88);
pub(super) const R_CAT_NAME: BoxRect = br(74, 692, 350, 28);
pub(super) const R_MOD_LIST: BoxRect = br(562, 42, 332, 312);

pub(super) const INPUT_FRAMES: [(i32, BoxRect); 14] = [
    (ID_LLM_MODEL, R_MODEL),
    (ID_LLM_BASE_URL, R_BASE_URL),
    (ID_LLM_KEY, R_KEY),
    (ID_VOLUME, R_VOLUME),
    (ID_DATA_DIR, R_DATA_DIR),
    (ID_REM_LIST, R_REM_LIST),
    (ID_REM_TEXT, R_REM_TEXT),
    (ID_REM_EVERY, R_REM_EVERY),
    (ID_REM_WINDOW, R_REM_WINDOW),
    (ID_REM_AT, R_REM_AT),
    (ID_REM_DAYS, R_REM_DAYS),
    (ID_INST_LIST, R_INST_LIST),
    (ID_CAT_NAME, R_CAT_NAME),
    (ID_MOD_LIST, R_MOD_LIST),
];

/// 根据当前提醒模式返回 `ID_REM_AT` 的逻辑外框（每天模式让位给 `ID_REM_DAYS`）。
pub(super) const fn rem_at_frame(rem_mode: usize) -> BoxRect {
    if rem_mode == 1 {
        R_REM_AT_DAILY
    } else {
        R_REM_AT
    }
}

/// 返回给定输入框在当前提醒模式下的逻辑外框。
pub(super) const fn input_frame_for_mode(id: i32, default: BoxRect, rem_mode: usize) -> BoxRect {
    if id == ID_REM_AT {
        rem_at_frame(rem_mode)
    } else {
        default
    }
}

pub(super) fn visible_input_frame(id: i32, rem_mode: usize) -> bool {
    match id {
        ID_REM_AT => rem_mode != 0,
        ID_REM_DAYS => rem_mode == 1,
        ID_REM_EVERY | ID_REM_WINDOW => rem_mode == 0,
        _ => true,
    }
}

pub(super) struct Builder {
    pub(super) hwnd: HWND,
    pub(super) inst: HINSTANCE,
    pub(super) dpi: i32,
    pub(super) fonts: FontHandles,
}

impl Builder {
    pub(super) unsafe fn label_with(
        &self,
        id: i32,
        text: &str,
        r: BoxRect,
        font: HFONT,
        extra: u32,
    ) {
        let spec = ChildSpec {
            class: "STATIC",
            text,
            style: WS_CHILD | WS_VISIBLE | WINDOW_STYLE(extra),
            x: r.x,
            y: r.y,
            w: r.w,
            h: r.h,
            id,
        };
        unsafe {
            let _ = spawn_child(self.hwnd, self.inst, font, self.dpi, &spec);
        }
    }

    pub(super) unsafe fn label(&self, id: i32, text: &str, r: BoxRect, section: bool) {
        let font = if section {
            self.fonts.section
        } else {
            self.fonts.body
        };
        unsafe { self.label_with(id, text, r, font, 0) };
    }

    pub(super) unsafe fn edit(&self, id: i32, text: &str, frame: BoxRect, extra: u32, cue: &str) {
        let inner = frame.edit_inner();
        let spec = ChildSpec {
            class: "EDIT",
            text,
            style: WS_CHILD | WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE(extra),
            x: inner.x,
            y: inner.y,
            w: inner.w,
            h: inner.h,
            id,
        };
        let h = unsafe { spawn_child(self.hwnd, self.inst, self.fonts.body, self.dpi, &spec) };
        if !cue.is_empty() {
            unsafe { set_cue_banner(h, cue) };
        }
    }

    unsafe fn toggle(&self, id: i32, text: &str, r: BoxRect, checked: bool) {
        let spec = ChildSpec {
            class: "BUTTON",
            text,
            style: WS_CHILD | WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE(BS_OWNERDRAW as u32),
            x: r.x,
            y: r.y,
            w: r.w,
            h: r.h,
            id,
        };
        let h = unsafe { spawn_child(self.hwnd, self.inst, self.fonts.body, self.dpi, &spec) };
        unsafe {
            widgets::attach_widget(
                h,
                WidgetKind::Toggle {
                    align: ToggleAlign::Right,
                    bg: SurfaceRole::Card,
                },
                checked,
            );
        }
    }

    pub(super) unsafe fn button(
        &self,
        id: i32,
        text: &str,
        r: BoxRect,
        kind: ButtonKind,
        bg: SurfaceRole,
    ) -> HWND {
        let font = if matches!(kind, ButtonKind::Primary) {
            self.fonts.semibold
        } else {
            self.fonts.body
        };
        let spec = ChildSpec {
            class: "BUTTON",
            text,
            style: WS_CHILD | WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE(BS_OWNERDRAW as u32),
            x: r.x,
            y: r.y,
            w: r.w,
            h: r.h,
            id,
        };
        let h = unsafe { spawn_child(self.hwnd, self.inst, font, self.dpi, &spec) };
        unsafe { widgets::attach_widget(h, WidgetKind::Push { kind, bg }, false) };
        h
    }

    pub(super) unsafe fn listbox(&self, id: i32, frame: BoxRect) -> HWND {
        let inner = frame.list_inner();
        let spec = ChildSpec {
            class: "LISTBOX",
            text: "",
            style: WS_CHILD
                | WS_VISIBLE
                | WS_VSCROLL
                | WS_TABSTOP
                | WINDOW_STYLE((LBS_NOTIFY | LBS_NOINTEGRALHEIGHT) as u32),
            x: inner.x,
            y: inner.y,
            w: inner.w,
            h: inner.h,
            id,
        };
        unsafe { spawn_child(self.hwnd, self.inst, self.fonts.body, self.dpi, &spec) }
    }
}
