//! 设置面板子控件构建器：封装静态文本、输入框、开关、按钮、列表框、下拉选择框与分段控件的创建。

use whisker_render::ui::controls::{ButtonKind, ToggleAlign};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Gdi::HFONT;

use crate::ui::{
    ChildSpec, SurfaceRole, segmented, set_cue_banner, spawn_child,
    widgets::{self, WidgetKind},
};

use super::super::sidebar::SIDEBAR_W;
use super::super::*;
use super::{BoxRect, FontHandles};

pub(in crate::settings_dialog) struct Builder {
    pub(in crate::settings_dialog) hwnd: HWND,
    pub(in crate::settings_dialog) inst: HINSTANCE,
    pub(in crate::settings_dialog) dpi: i32,
    pub(in crate::settings_dialog) fonts: FontHandles,
}

impl Builder {
    pub(in crate::settings_dialog) unsafe fn label_with(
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
            x: r.x - SIDEBAR_W,
            y: r.y,
            w: r.w,
            h: r.h,
            id,
        };
        unsafe {
            let _ = spawn_child(self.hwnd, self.inst, font, self.dpi, &spec);
        }
    }

    pub(in crate::settings_dialog) unsafe fn label(
        &self,
        id: i32,
        text: &str,
        r: BoxRect,
        section: bool,
    ) {
        let font = if section {
            self.fonts.section
        } else {
            self.fonts.body
        };
        unsafe { self.label_with(id, text, r, font, 0) };
    }

    pub(in crate::settings_dialog) unsafe fn edit(
        &self,
        id: i32,
        text: &str,
        frame: BoxRect,
        extra: u32,
        cue: &str,
    ) {
        let inner = frame.edit_inner();
        let spec = ChildSpec {
            class: "EDIT",
            text,
            style: WS_CHILD | WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE(extra),
            x: inner.x - SIDEBAR_W,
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

    pub(in crate::settings_dialog) unsafe fn toggle(
        &self,
        id: i32,
        text: &str,
        r: BoxRect,
        checked: bool,
    ) {
        let spec = ChildSpec {
            class: "BUTTON",
            text,
            style: WS_CHILD | WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE(BS_OWNERDRAW as u32),
            x: r.x - SIDEBAR_W,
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

    pub(in crate::settings_dialog) unsafe fn button(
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
            x: r.x - SIDEBAR_W,
            y: r.y,
            w: r.w,
            h: r.h,
            id,
        };
        let h = unsafe { spawn_child(self.hwnd, self.inst, font, self.dpi, &spec) };
        unsafe { widgets::attach_widget(h, WidgetKind::Push { kind, bg }, false) };
        h
    }

    pub(in crate::settings_dialog) unsafe fn listbox(&self, id: i32, frame: BoxRect) -> HWND {
        let inner = frame.list_inner();
        let spec = ChildSpec {
            class: "LISTBOX",
            text: "",
            style: WS_CHILD
                | WS_VISIBLE
                | WS_VSCROLL
                | WS_TABSTOP
                | WINDOW_STYLE((LBS_NOTIFY | LBS_NOINTEGRALHEIGHT) as u32),
            x: inner.x - SIDEBAR_W,
            y: inner.y,
            w: inner.w,
            h: inner.h,
            id,
        };
        unsafe { spawn_child(self.hwnd, self.inst, self.fonts.body, self.dpi, &spec) }
    }

    pub(in crate::settings_dialog) unsafe fn combo(
        &self,
        id: i32,
        r: BoxRect,
        labels: &[&str],
        selected: usize,
    ) -> HWND {
        let spec = ChildSpec {
            class: "COMBOBOX",
            text: "",
            style: WS_CHILD
                | WS_VISIBLE
                | WS_VSCROLL
                | WS_TABSTOP
                | WINDOW_STYLE(CBS_DROPDOWNLIST as u32),
            x: r.x - SIDEBAR_W,
            y: r.y,
            w: r.w,
            h: 180,
            id,
        };
        let h = unsafe { spawn_child(self.hwnd, self.inst, self.fonts.body, self.dpi, &spec) };
        for label in labels {
            let wide = to_wide(label);
            unsafe {
                SendMessageW(
                    h,
                    CB_ADDSTRING_MSG,
                    Some(WPARAM(0)),
                    Some(LPARAM(wide.as_ptr() as isize)),
                );
            }
        }
        if !labels.is_empty() {
            let idx = selected.min(labels.len() - 1);
            unsafe {
                SendMessageW(h, CB_SETCURSEL_MSG, Some(WPARAM(idx)), Some(LPARAM(0)));
            }
        }
        h
    }

    pub(in crate::settings_dialog) unsafe fn segmented(
        &self,
        id: i32,
        labels: &[&str],
        selected: usize,
        bg: SurfaceRole,
        r: BoxRect,
    ) {
        let _ = unsafe {
            segmented::create_segmented(
                self.hwnd,
                self.inst,
                (self.fonts.body, self.fonts.semibold),
                self.dpi,
                &segmented::SegmentedSpec {
                    labels,
                    selected,
                    bg,
                    x: r.x - SIDEBAR_W,
                    y: r.y,
                    w: r.w,
                    h: r.h,
                    id,
                },
            )
        };
    }
}
