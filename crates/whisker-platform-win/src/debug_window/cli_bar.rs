//! 调试窗口底部全宽卡片（Card 10）：常用 CLI 快捷入口控件构建与点击派发。
//! 子模块导航：按钮点击派发 `actions`、控件 ID、微动作白名单、快捷模板与几何表 `catalog`。

use whisker_render::ui::controls::ButtonKind;
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Gdi::HFONT;
use windows::Win32::UI::WindowsAndMessaging::{
    BS_OWNERDRAW, CBS_DROPDOWNLIST, ES_AUTOHSCROLL, SendMessageW, WINDOW_STYLE, WS_CHILD,
    WS_TABSTOP, WS_VISIBLE, WS_VSCROLL,
};

use crate::{
    to_wide,
    ui::{
        ChildSpec, SurfaceRole, UiFonts, set_cue_banner, spawn_child,
        widgets::{self, WidgetKind},
    },
};

use super::{
    CB_ADDSTRING_MSG, CB_GETCURSEL_MSG, CB_SETCURSEL_MSG, CtrlSet, DEBUG_WIN,
    paint::{CLI_CARD_Y, CLI_INNER_X, LRect},
    push_action,
};

mod actions;
mod catalog;
pub(super) use actions::handle_click;
#[cfg(test)]
pub(super) use catalog::CLI_BUTTON_RECTS;
pub(super) use catalog::{
    CLI_EDIT_RECTS, ID_CLI_BTN_BASE, ID_CLI_INST_EDIT, ID_CLI_INST_START, ID_CLI_INST_STOP,
    ID_CLI_MICRO_BTN, ID_CLI_MICRO_COMBO, ID_CLI_REPLAY_BROWSE, ID_CLI_REPLAY_BTN,
    ID_CLI_REPLAY_EDIT, ID_CLI_SAY_BTN, ID_CLI_SAY_EDIT, ID_CLI_SAY_KIND_COMBO, cli_edit_rect,
    is_cli_edit_id,
};
use catalog::{
    CLI_ROW1_Y, CLI_ROW2_Y, CLI_ROW3_Y, MICRO_IDS, R_INST_EDIT, R_MICRO_COMBO, R_REPLAY_EDIT,
    R_SAY_EDIT, R_SAY_KIND_COMBO, SAY_KINDS, SIMPLE_BTNS,
};

const SS_NOPREFIX_VAL: u32 = 0x0080;
const SS_CENTERIMAGE_VAL: u32 = 0x0200;

#[derive(Clone, Copy)]
struct BarCtx {
    parent: HWND,
    inst: HINSTANCE,
    dpi: i32,
}

impl BarCtx {
    unsafe fn ctrl(
        self,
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

    unsafe fn btn(self, font: HFONT, text: &str, r: LRect, id: i32) {
        let style = WS_TABSTOP.0 | BS_OWNERDRAW as u32;
        let h = unsafe { self.ctrl(font, "BUTTON", text, style, r, id) };
        let kind = WidgetKind::Push {
            kind: ButtonKind::Secondary,
            bg: SurfaceRole::Card,
        };
        unsafe { widgets::attach_widget(h, kind, false) };
    }

    unsafe fn edit(self, font: HFONT, frame: LRect, id: i32, cue: &str) -> HWND {
        let style = WS_TABSTOP.0 | ES_AUTOHSCROLL as u32;
        let h = unsafe { self.ctrl(font, "EDIT", "", style, frame.edit_inner(), id) };
        unsafe { set_cue_banner(h, cue) };
        h
    }
}

/// 在滚动视口底部构建 Card 11「常用 CLI 快捷入口」的全部控件并回填句柄。
pub(super) unsafe fn build_cli_bar(
    pane: HWND,
    inst: HINSTANCE,
    fonts: &UiFonts,
    dpi: i32,
    ctrls: &mut CtrlSet,
) {
    let ctx = BarCtx {
        parent: pane,
        inst,
        dpi,
    };
    let body = fonts.caption;
    let bold = fonts.section;
    let lbl_style = SS_NOPREFIX_VAL | SS_CENTERIMAGE_VAL;
    unsafe {
        let _ = ctx.ctrl(
            bold,
            "STATIC",
            "常用 CLI 快捷入口（结果回填下方日志）",
            lbl_style,
            LRect::new(CLI_INNER_X, CLI_CARD_Y + 10, 420, 18),
            0,
        );
        for (i, &(label, x, w)) in SIMPLE_BTNS.iter().enumerate() {
            ctx.btn(
                body,
                label,
                LRect::new(x, CLI_ROW1_Y, w, 24),
                ID_CLI_BTN_BASE + i as i32,
            );
        }
        ctrls.cli_say_edit = ctx.edit(body, R_SAY_EDIT, ID_CLI_SAY_EDIT, "说话内容（默认测试句）");
        let kind_combo = ctx.ctrl(
            body,
            "COMBOBOX",
            "",
            CBS_DROPDOWNLIST as u32 | WS_TABSTOP.0 | WS_VSCROLL.0,
            R_SAY_KIND_COMBO.with_height(120),
            ID_CLI_SAY_KIND_COMBO,
        );
        for &(label, _) in &SAY_KINDS {
            let wide = to_wide(label);
            SendMessageW(
                kind_combo,
                CB_ADDSTRING_MSG,
                Some(WPARAM(0)),
                Some(LPARAM(wide.as_ptr() as isize)),
            );
        }
        SendMessageW(
            kind_combo,
            CB_SETCURSEL_MSG,
            Some(WPARAM(0)),
            Some(LPARAM(0)),
        );
        ctrls.cli_say_kind_combo = kind_combo;
        ctx.btn(
            body,
            "sim-say",
            LRect::new(238, CLI_ROW2_Y, 68, 24),
            ID_CLI_SAY_BTN,
        );
        let combo = ctx.ctrl(
            body,
            "COMBOBOX",
            "",
            CBS_DROPDOWNLIST as u32 | WS_TABSTOP.0 | WS_VSCROLL.0,
            R_MICRO_COMBO.with_height(180),
            ID_CLI_MICRO_COMBO,
        );
        for micro in MICRO_IDS {
            let wide = to_wide(micro);
            SendMessageW(
                combo,
                CB_ADDSTRING_MSG,
                Some(WPARAM(0)),
                Some(LPARAM(wide.as_ptr() as isize)),
            );
        }
        SendMessageW(combo, CB_SETCURSEL_MSG, Some(WPARAM(0)), Some(LPARAM(0)));
        ctrls.cli_micro_combo = combo;
        ctx.btn(
            body,
            "sim-micro",
            LRect::new(444, CLI_ROW2_Y, 76, 24),
            ID_CLI_MICRO_BTN,
        );
        ctrls.cli_inst_edit = ctx.edit(body, R_INST_EDIT, ID_CLI_INST_EDIT, "实例 ID（可留空）");
        ctx.btn(
            body,
            "instance start",
            LRect::new(688, CLI_ROW2_Y, 96, 24),
            ID_CLI_INST_START,
        );
        ctx.btn(
            body,
            "instance stop",
            LRect::new(790, CLI_ROW2_Y, 96, 24),
            ID_CLI_INST_STOP,
        );
        let _ = ctx.ctrl(
            body,
            "STATIC",
            "回放文件",
            lbl_style,
            LRect::new(CLI_INNER_X, CLI_ROW3_Y + 2, 54, 20),
            0,
        );
        ctrls.cli_replay_edit = ctx.edit(
            body,
            R_REPLAY_EDIT,
            ID_CLI_REPLAY_EDIT,
            ".ndjson 录制文件路径",
        );
        ctx.btn(
            body,
            "浏览…",
            LRect::new(718, CLI_ROW3_Y, 70, 24),
            ID_CLI_REPLAY_BROWSE,
        );
        ctx.btn(
            body,
            "replay",
            LRect::new(794, CLI_ROW3_Y, 92, 24),
            ID_CLI_REPLAY_BTN,
        );
    }
}
