//! 调试窗口的 DPI 缩放子控件构建器，统一封装标签、输入框、复选框与自绘按钮创建。

use whisker_render::ui::controls::ButtonKind;
use windows::Win32::Foundation::{HINSTANCE, HWND};
use windows::Win32::Graphics::Gdi::HFONT;
use windows::Win32::UI::WindowsAndMessaging::{
    BS_OWNERDRAW, ES_AUTOHSCROLL, WINDOW_STYLE, WS_CHILD, WS_TABSTOP, WS_VISIBLE,
};

use crate::ui::{
    ChildSpec, SurfaceRole, spawn_child,
    widgets::{self, WidgetKind},
};

use super::LRect;

pub(super) const SS_NOPREFIX_VAL: u32 = 0x0080;
pub(super) const SS_CENTERIMAGE_VAL: u32 = 0x0200;
pub(super) const ES_RIGHT_VAL: u32 = 0x0002;
pub(super) const ES_MULTILINE_VAL: u32 = 0x0004;
pub(super) const ES_AUTOVSCROLL_VAL: u32 = 0x0040;
pub(super) const ES_READONLY_VAL: u32 = 0x0800;

pub(super) struct Builder {
    pub(super) parent: HWND,
    pub(super) inst: HINSTANCE,
    pub(super) body: HFONT,
    pub(super) bold: HFONT,
    pub(super) dpi: i32,
}

impl Builder {
    pub(super) unsafe fn ctrl(
        &self,
        font: HFONT,
        class: &str,
        text: &str,
        style: u32,
        r: LRect,
        id: i32,
    ) -> HWND {
        let spec = ChildSpec {
            class,
            text,
            style: WINDOW_STYLE(WS_CHILD.0 | WS_VISIBLE.0 | style),
            x: r.x,
            y: r.y,
            w: r.w,
            h: r.h,
            id,
        };
        unsafe { spawn_child(self.parent, self.inst, font, self.dpi, &spec) }
    }

    pub(super) unsafe fn header(&self, text: &str, x: i32, y: i32, w: i32, id: i32) -> HWND {
        let f = SS_NOPREFIX_VAL | SS_CENTERIMAGE_VAL;
        unsafe { self.ctrl(self.bold, "STATIC", text, f, LRect::new(x, y, w, 18), id) }
    }

    pub(super) unsafe fn label(&self, text: &str, r: LRect, single: bool, id: i32) -> HWND {
        let f = SS_NOPREFIX_VAL | if single { SS_CENTERIMAGE_VAL } else { 0 };
        unsafe { self.ctrl(self.body, "STATIC", text, f, r, id) }
    }

    pub(super) unsafe fn edit(&self, frame: LRect, id: i32, extra: u32) -> HWND {
        let style = WS_TABSTOP.0 | ES_AUTOHSCROLL as u32 | ES_RIGHT_VAL | extra;
        unsafe { self.ctrl(self.body, "EDIT", "", style, frame.edit_inner(), id) }
    }

    pub(super) unsafe fn checkbox(&self, text: &str, x: i32, y: i32, w: i32, id: i32) -> HWND {
        let st = WS_TABSTOP.0 | BS_OWNERDRAW as u32;
        let h = unsafe { self.ctrl(self.body, "BUTTON", text, st, LRect::new(x, y, w, 21), id) };
        let kind = WidgetKind::Checkbox {
            bg: SurfaceRole::Card,
        };
        unsafe { widgets::attach_widget(h, kind, false) };
        h
    }

    pub(super) unsafe fn button(
        &self,
        text: &str,
        r: LRect,
        id: i32,
        kind: ButtonKind,
        bg: SurfaceRole,
    ) -> HWND {
        let font = if matches!(kind, ButtonKind::Primary) {
            self.bold
        } else {
            self.body
        };
        let style = WS_TABSTOP.0 | BS_OWNERDRAW as u32;
        let h = unsafe { self.ctrl(font, "BUTTON", text, style, r, id) };
        unsafe { widgets::attach_widget(h, WidgetKind::Push { kind, bg }, false) };
        h
    }
}
