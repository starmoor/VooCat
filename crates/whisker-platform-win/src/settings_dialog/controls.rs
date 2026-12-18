//! 设置面板的 macOS 15 分组卡片布局、控件创建与 `WM_DPICHANGED` 重排表。
//! 子模块导航：分组卡片控件填充 `populate`。

use whisker_render::ui::{
    CardSpec, DividerSpec, InputSpec,
    controls::{ButtonKind, ToggleAlign},
};
use windows::Win32::Graphics::Gdi::HFONT;

use crate::ui::{
    ChildSpec, SurfaceRole, move_child, segmented, set_child_font, set_cue_banner, spawn_child,
    widgets::{self, WidgetKind},
};

use super::*;

mod populate;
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

#[derive(Clone, Copy)]
enum FontSlot {
    Body,
    Semibold,
    Section,
    Caption,
    Segmented,
}

const LAYOUT_TABLE: &[(i32, BoxRect, FontSlot)] = &[
    (ID_SEC_LLM, br(22, 10, 120, 18), FontSlot::Section),
    (ID_LLM_ENABLED, br(30, 36, 136, 26), FontSlot::Body),
    (ID_LBL_PROVIDER, br(202, 40, 48, 18), FontSlot::Body),
    (ID_LLM_PROVIDER, br(254, 36, 264, 26), FontSlot::Segmented),
    (ID_LBL_MODEL, br(30, 77, 56, 18), FontSlot::Body),
    (ID_LLM_MODEL, R_MODEL.edit_inner(), FontSlot::Body),
    (ID_LLM_MODEL_PICK, R_MODEL_PICK, FontSlot::Body),
    (ID_LLM_MODEL_FETCH, br(448, 72, 70, 28), FontSlot::Body),
    (ID_LLM_MODEL_HINT, br(90, 102, 428, 16), FontSlot::Caption),
    (ID_LBL_BASE_URL, br(30, 133, 56, 18), FontSlot::Body),
    (ID_LLM_BASE_URL, R_BASE_URL.edit_inner(), FontSlot::Body),
    (ID_LBL_KEY, br(286, 133, 58, 18), FontSlot::Body),
    (ID_LLM_KEY, R_KEY.edit_inner(), FontSlot::Body),
    (ID_SEC_GENERAL, br(22, 174, 120, 18), FontSlot::Section),
    (ID_LBL_VOLUME, br(30, 209, 82, 18), FontSlot::Body),
    (ID_VOLUME, R_VOLUME.edit_inner(), FontSlot::Body),
    (ID_MUTED, br(202, 205, 86, 26), FontSlot::Body),
    (ID_AUTOSTART, br(358, 205, 160, 26), FontSlot::Body),
    (ID_LBL_WANDER, br(30, 252, 64, 18), FontSlot::Body),
    (ID_WANDER, br(206, 248, 312, 26), FontSlot::Segmented),
    (ID_DND, br(30, 287, 118, 26), FontSlot::Body),
    (ID_LBL_SHADOW_STYLE, br(202, 291, 60, 18), FontSlot::Body),
    (ID_SHADOW_STYLE, br(266, 287, 252, 26), FontSlot::Segmented),
    (ID_LBL_DATA_DIR, br(30, 329, 60, 18), FontSlot::Body),
    (ID_DATA_DIR, R_DATA_DIR.edit_inner(), FontSlot::Body),
    (ID_DATA_DIR_OPEN, br(344, 324, 84, 28), FontSlot::Body),
    (ID_DATA_DIR_CHANGE, br(434, 324, 84, 28), FontSlot::Body),
    (ID_DATA_DIR_HINT, br(30, 355, 488, 18), FontSlot::Caption),
    (ID_SEC_REM, br(22, 388, 120, 18), FontSlot::Section),
    (ID_REM_PRUNE, R_REM_PRUNE, FontSlot::Body),
    (ID_REM_LIST, R_REM_LIST.list_inner(), FontSlot::Body),
    (ID_REM_DEL, R_REM_DEL, FontSlot::Body),
    (ID_REM_TOGGLE, R_REM_TOGGLE, FontSlot::Body),
    (ID_REM_MODE, br(30, 484, 240, 26), FontSlot::Segmented),
    (ID_REM_HINT, R_REM_HINT, FontSlot::Caption),
    (ID_REM_TEXT, R_REM_TEXT.edit_inner(), FontSlot::Body),
    (ID_UNIT_EVERY, br(240, 523, 16, 18), FontSlot::Body),
    (ID_REM_EVERY, R_REM_EVERY.edit_inner(), FontSlot::Body),
    (ID_UNIT_MIN, br(308, 523, 16, 18), FontSlot::Body),
    (ID_REM_WINDOW, R_REM_WINDOW.edit_inner(), FontSlot::Body),
    (ID_REM_AT, R_REM_AT.edit_inner(), FontSlot::Body),
    (ID_REM_DAYS, R_REM_DAYS.edit_inner(), FontSlot::Body),
    (ID_REM_ADD, br(434, 518, 84, 28), FontSlot::Body),
    (ID_SEC_INST, br(22, 566, 120, 18), FontSlot::Section),
    (ID_INST_LIST, R_INST_LIST.list_inner(), FontSlot::Body),
    (ID_INST_NEW, br(434, 596, 84, 26), FontSlot::Body),
    (ID_INST_STOP, br(434, 627, 84, 26), FontSlot::Body),
    (ID_INST_DEL, br(434, 658, 84, 26), FontSlot::Body),
    (ID_LBL_CAT_NAME, br(30, 697, 40, 18), FontSlot::Body),
    (ID_CAT_NAME, R_CAT_NAME.edit_inner(), FontSlot::Body),
    (ID_INST_RENAME, br(434, 692, 84, 28), FontSlot::Body),
    (ID_SEC_MODS, br(554, 10, 160, 18), FontSlot::Section),
    (ID_MOD_LIST, R_MOD_LIST.list_inner(), FontSlot::Body),
    (ID_MOD_HINT, br(562, 360, 332, 36), FontSlot::Caption),
    (ID_MOD_TOGGLE, br(562, 402, 82, 28), FontSlot::Body),
    (ID_MOD_RELOAD, br(650, 402, 68, 28), FontSlot::Body),
    (ID_MOD_IMPORT, br(724, 402, 90, 28), FontSlot::Body),
    (ID_MOD_UNINSTALL, br(820, 402, 74, 28), FontSlot::Body),
    (ID_SEC_TOKEN, br(554, 452, 160, 18), FontSlot::Section),
    (ID_TOKEN_NOTE, br(562, 485, 264, 18), FontSlot::Caption),
    (ID_TOKEN_REFRESH, br(832, 482, 62, 24), FontSlot::Body),
    (ID_TOKEN_TEXT, br(562, 512, 332, 206), FontSlot::Caption),
    (ID_CANCEL, br(738, 750, 80, 28), FontSlot::Body),
    (ID_SAVE, br(828, 750, 80, 28), FontSlot::Semibold),
];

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

/// 在 `WM_DPICHANGED` 时按新 DPI 与当前提醒模式重排全部子控件并切换字体，保留所有已输入内容与选项。
pub(super) unsafe fn apply_layout(hwnd: HWND, dpi: i32, fonts: FontHandles, rem_mode: usize) {
    for &(id, base_r, slot) in LAYOUT_TABLE {
        let r = if id == ID_REM_AT {
            rem_at_frame(rem_mode).edit_inner()
        } else {
            base_r
        };
        let Ok(ctrl) = (unsafe { GetDlgItem(Some(hwnd), id) }) else {
            continue;
        };
        unsafe {
            match slot {
                FontSlot::Body => set_child_font(ctrl, fonts.body),
                FontSlot::Semibold => set_child_font(ctrl, fonts.semibold),
                FontSlot::Section => set_child_font(ctrl, fonts.section),
                FontSlot::Caption => set_child_font(ctrl, fonts.caption),
                FontSlot::Segmented => {
                    segmented::update_style(ctrl, (fonts.body, fonts.semibold), dpi)
                }
            }
            move_child(ctrl, dpi, r.x, r.y, r.w, r.h);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_owner_draw_controls_match_card_and_window_surfaces() {
        let card_ids = [
            ID_LLM_ENABLED,
            ID_LLM_PROVIDER,
            ID_LLM_MODEL_PICK,
            ID_LLM_MODEL_FETCH,
            ID_MUTED,
            ID_AUTOSTART,
            ID_WANDER,
            ID_DND,
            ID_SHADOW_STYLE,
            ID_DATA_DIR_OPEN,
            ID_DATA_DIR_CHANGE,
            ID_REM_DEL,
            ID_REM_TOGGLE,
            ID_REM_MODE,
            ID_REM_ADD,
            ID_INST_NEW,
            ID_INST_STOP,
            ID_INST_DEL,
            ID_INST_RENAME,
            ID_MOD_TOGGLE,
            ID_MOD_RELOAD,
            ID_MOD_IMPORT,
            ID_MOD_UNINSTALL,
            ID_TOKEN_REFRESH,
        ];
        for id in card_ids {
            let (_, r, _) = LAYOUT_TABLE.iter().find(|(cid, _, _)| *cid == id).unwrap();
            assert_eq!(
                SurfaceRole::for_rect(r.x as f32, r.y as f32, r.w as f32, r.h as f32, &CARDS),
                SurfaceRole::Card,
                "设置面板卡片控件 {id} 必须落在分组卡片内"
            );
        }
        for id in [ID_REM_PRUNE, ID_CANCEL, ID_SAVE] {
            let (_, r, _) = LAYOUT_TABLE.iter().find(|(cid, _, _)| *cid == id).unwrap();
            assert_eq!(
                SurfaceRole::for_rect(r.x as f32, r.y as f32, r.w as f32, r.h as f32, &CARDS),
                SurfaceRole::Window,
                "设置面板窗口底板按钮 {id} 必须落在窗口底板上"
            );
        }
    }

    fn rects_overlap(a: BoxRect, b: BoxRect) -> bool {
        a.x < b.x + b.w && a.x + a.w > b.x && a.y < b.y + b.h && a.y + a.h > b.y
    }

    fn visible_in_mode(id: i32, rem_mode: usize) -> bool {
        match id {
            ID_UNIT_EVERY | ID_UNIT_MIN => rem_mode == 0,
            _ => visible_input_frame(id, rem_mode),
        }
    }

    #[test]
    fn reminder_controls_fit_surfaces_and_avoid_overlaps() {
        let rem_card = CARDS[2].rect;
        for id in [ID_REM_HINT, ID_REM_TOGGLE, ID_REM_DEL] {
            let (_, r, _) = LAYOUT_TABLE.iter().find(|(cid, _, _)| *cid == id).unwrap();
            assert!(r.x as f32 >= rem_card.x && (r.x + r.w) as f32 <= rem_card.right());
            assert!(r.y as f32 >= rem_card.y && (r.y + r.h) as f32 <= rem_card.bottom());
        }
        let (_, prune, _) = LAYOUT_TABLE
            .iter()
            .find(|(cid, _, _)| *cid == ID_REM_PRUNE)
            .unwrap();
        assert_eq!((prune.x, prune.y, prune.w, prune.h), (426, 381, 92, 24));
        for card in &CARDS {
            let cr = br(
                card.rect.x as i32,
                card.rect.y as i32,
                card.rect.w as i32,
                card.rect.h as i32,
            );
            assert!(!rects_overlap(*prune, cr), "ID_REM_PRUNE 不得侵入分组卡片");
        }
        for rem_mode in 0..=2 {
            let visible_layout: Vec<(i32, BoxRect)> = LAYOUT_TABLE
                .iter()
                .filter(|&&(id, _, _)| visible_in_mode(id, rem_mode))
                .map(|&(id, r, _)| {
                    let r = if id == ID_REM_AT {
                        rem_at_frame(rem_mode).edit_inner()
                    } else {
                        r
                    };
                    (id, r)
                })
                .collect();
            let visible_frames: Vec<(i32, BoxRect)> = INPUT_FRAMES
                .iter()
                .filter(|&&(id, _)| visible_input_frame(id, rem_mode))
                .map(|&(id, r)| (id, input_frame_for_mode(id, r, rem_mode)))
                .collect();
            for target in [ID_REM_HINT, ID_REM_TOGGLE, ID_REM_PRUNE, ID_REM_DAYS] {
                let Some(&(_, tr)) = visible_layout.iter().find(|&&(id, _)| id == target) else {
                    continue;
                };
                for &(id, r) in &visible_layout {
                    if id != target {
                        assert!(
                            !rects_overlap(tr, r),
                            "mode={rem_mode}: 控件 {target} 与 {id} 重叠"
                        );
                    }
                }
                for &(id, r) in &visible_frames {
                    if id != target {
                        assert!(
                            !rects_overlap(tr, r),
                            "mode={rem_mode}: 控件 {target} 与外框 {id} 重叠"
                        );
                    }
                }
            }
        }
    }
}
