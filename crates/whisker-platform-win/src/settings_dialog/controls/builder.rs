//! 设置面板子控件构建器：封装主窗口固定控件与滚动视口分页控件（自动平移坐标）的创建。

use whisker_render::ui::controls::{ButtonKind, ToggleAlign};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Gdi::HFONT;

use crate::ui::{
    ChildSpec, SurfaceRole, dropdown, segmented, set_cue_banner, slider, spawn_child,
    widgets::{self, WidgetKind},
};

use super::super::sidebar::SIDEBAR_W;
use super::super::*;
use super::{BoxRect, FontHandles, HEADER_H};

pub(in crate::settings_dialog) struct Builder {
    pub(in crate::settings_dialog) host: HWND,
    pub(in crate::settings_dialog) pane: HWND,
    pub(in crate::settings_dialog) inst: HINSTANCE,
    pub(in crate::settings_dialog) dpi: i32,
    pub(in crate::settings_dialog) fonts: FontHandles,
}

impl Builder {
    const fn to_pane(r: BoxRect) -> BoxRect {
        BoxRect::new(r.x - SIDEBAR_W, r.y - HEADER_H, r.w, r.h)
    }

    pub(in crate::settings_dialog) unsafe fn host_label(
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
        let spec = ChildSpec {
            class: "STATIC",
            text,
            style: WS_CHILD | WS_VISIBLE,
            x: r.x,
            y: r.y,
            w: r.w,
            h: r.h,
            id,
        };
        unsafe {
            let _ = spawn_child(self.host, self.inst, font, self.dpi, &spec);
        }
    }

    pub(in crate::settings_dialog) unsafe fn host_button(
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
        let h = unsafe { spawn_child(self.host, self.inst, font, self.dpi, &spec) };
        unsafe { widgets::attach_widget(h, WidgetKind::Push { kind, bg }, false) };
        h
    }

    pub(in crate::settings_dialog) unsafe fn label_with(
        &self,
        id: i32,
        text: &str,
        r: BoxRect,
        font: HFONT,
        extra: u32,
    ) {
        let p = Self::to_pane(r);
        let spec = ChildSpec {
            class: "STATIC",
            text,
            style: WS_CHILD | WS_VISIBLE | WINDOW_STYLE(extra),
            x: p.x,
            y: p.y,
            w: p.w,
            h: p.h,
            id,
        };
        unsafe {
            let _ = spawn_child(self.pane, self.inst, font, self.dpi, &spec);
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
        let inner = Self::to_pane(frame.edit_inner());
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
        let h = unsafe { spawn_child(self.pane, self.inst, self.fonts.body, self.dpi, &spec) };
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
        let p = Self::to_pane(r);
        let spec = ChildSpec {
            class: "BUTTON",
            text,
            style: WS_CHILD | WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE(BS_OWNERDRAW as u32),
            x: p.x,
            y: p.y,
            w: p.w,
            h: p.h,
            id,
        };
        let h = unsafe { spawn_child(self.pane, self.inst, self.fonts.body, self.dpi, &spec) };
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
        let p = Self::to_pane(r);
        let font = if matches!(kind, ButtonKind::Primary) {
            self.fonts.semibold
        } else {
            self.fonts.body
        };
        let spec = ChildSpec {
            class: "BUTTON",
            text,
            style: WS_CHILD | WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE(BS_OWNERDRAW as u32),
            x: p.x,
            y: p.y,
            w: p.w,
            h: p.h,
            id,
        };
        let h = unsafe { spawn_child(self.pane, self.inst, font, self.dpi, &spec) };
        unsafe { widgets::attach_widget(h, WidgetKind::Push { kind, bg }, false) };
        h
    }

    pub(in crate::settings_dialog) unsafe fn listbox(&self, id: i32, frame: BoxRect) -> HWND {
        let inner = Self::to_pane(frame.list_inner());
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
        unsafe { spawn_child(self.pane, self.inst, self.fonts.body, self.dpi, &spec) }
    }

    pub(in crate::settings_dialog) unsafe fn combo(
        &self,
        id: i32,
        r: BoxRect,
        labels: &[&str],
        selected: usize,
    ) -> HWND {
        let p = Self::to_pane(r);
        unsafe {
            dropdown::create_dropdown(
                self.pane,
                self.inst,
                self.fonts.body,
                self.dpi,
                &dropdown::DropdownSpec {
                    labels,
                    selected,
                    bg: SurfaceRole::Card,
                    x: p.x,
                    y: p.y,
                    w: p.w,
                    h: p.h,
                    id,
                },
            )
        }
    }

    pub(in crate::settings_dialog) unsafe fn segmented(
        &self,
        id: i32,
        r: BoxRect,
        labels: &[&str],
        selected: usize,
    ) -> HWND {
        let p = Self::to_pane(r);
        unsafe {
            segmented::create_segmented(
                self.pane,
                self.inst,
                (self.fonts.body, self.fonts.semibold),
                self.dpi,
                &segmented::SegmentedSpec {
                    labels,
                    selected,
                    bg: SurfaceRole::Card,
                    x: p.x,
                    y: p.y,
                    w: p.w,
                    h: p.h,
                    id,
                },
            )
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(in crate::settings_dialog) unsafe fn slider(
        &self,
        id: i32,
        r: BoxRect,
        min: i32,
        max: i32,
        step: i32,
        value: i32,
        snap_value: Option<i32>,
        suffix: &'static str,
    ) -> HWND {
        let p = Self::to_pane(r);
        unsafe {
            slider::create_slider(
                self.pane,
                self.inst,
                self.fonts.body,
                self.dpi,
                &slider::SliderSpec {
                    min,
                    max,
                    step,
                    value,
                    snap_value,
                    suffix,
                    bg: SurfaceRole::Card,
                    x: p.x,
                    y: p.y,
                    w: p.w,
                    h: p.h,
                    id,
                },
            )
        }
    }
}
