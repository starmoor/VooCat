//! 「今日便签」无边框圆角毛玻璃浮窗的 macOS 15 分组卡片逻辑布局、子控件创建、列表刷新与 DPI 重排。

use whisker_platform::sticky_notes::{MAX_STICKY_NOTES, StickyNoteList};
use whisker_render::ui::{CardSpec, DividerSpec, InputSpec, controls::ButtonKind};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Gdi::{HFONT, InvalidateRect};
use windows::Win32::UI::WindowsAndMessaging::{
    BS_OWNERDRAW, ES_AUTOHSCROLL, GetDlgItem, SW_HIDE, SW_SHOW, SendMessageW, SetWindowTextW,
    ShowWindow, WINDOW_STYLE, WS_CHILD, WS_TABSTOP, WS_VISIBLE,
};
use windows::core::PCWSTR;

use crate::{
    to_wide,
    ui::{
        ChildSpec, SurfaceRole, move_child, set_cue_banner, spawn_child,
        widgets::{self, WidgetKind},
    },
};

pub(super) const CLIENT_W: i32 = 380;
pub(super) const CLIENT_H: i32 = 396;

pub(super) const ID_EMPTY_LABEL: i32 = 4303;
pub(super) const ID_NOTE_INPUT: i32 = 4304;
pub(super) const ID_NOTE_ADD: i32 = 4305;
pub(super) const ID_NOTE_CLEAR: i32 = 4306;
pub(super) const ID_HINT_LABEL: i32 = 4307;

/// 5 条便签目标复选框 ID（`4310..=4314`）与对应删除按钮 ID（`4320..=4324`）。
pub(super) const ID_ROW_CHECK_BASE: i32 = 4310;
pub(super) const ID_ROW_DEL_BASE: i32 = 4320;

const BM_SETCHECK_MSG: u32 = 0x00F1;
const EM_SETLIMITTEXT: u32 = 0x00C5;
const SS_NOPREFIX_VAL: u32 = 0x0080;
const SS_ENDELLIPSIS_VAL: u32 = 0x4000;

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

pub(super) const CARDS: [CardSpec; 1] = [CardSpec::new(14.0, 44.0, 352.0, 294.0)];

pub(super) const DIVIDERS: [DividerSpec; 2] = [
    DividerSpec {
        x0: 26.0,
        x1: 354.0,
        y: 266.0,
    },
    DividerSpec {
        x0: 14.0,
        x1: 366.0,
        y: 346.0,
    },
];

pub(super) const R_COUNT: BoxRect = BoxRect::new(220, 7, 118, 24);
pub(super) const R_EMPTY: BoxRect = BoxRect::new(28, 136, 324, 22);
pub(super) const R_INPUT: BoxRect = BoxRect::new(26, 278, 252, 28);
pub(super) const R_ADD: BoxRect = BoxRect::new(286, 278, 68, 28);
pub(super) const R_HINT: BoxRect = BoxRect::new(26, 312, 328, 18);
pub(super) const R_CLEAR: BoxRect = BoxRect::new(258, 356, 108, 28);

pub(super) const fn row_check_rect(idx: usize) -> BoxRect {
    BoxRect::new(26, 56 + (idx as i32) * 40, 292, 28)
}

pub(super) const fn row_del_rect(idx: usize) -> BoxRect {
    BoxRect::new(324, 58 + (idx as i32) * 40, 30, 24)
}

pub(super) const INPUT_FRAMES: [(i32, BoxRect); 1] = [(ID_NOTE_INPUT, R_INPUT)];

#[derive(Clone, Copy)]
pub(super) struct FontHandles {
    pub(super) body: HFONT,
    pub(super) caption: HFONT,
}

pub(super) fn is_secondary_static(id: i32) -> bool {
    matches!(id, ID_EMPTY_LABEL | ID_HINT_LABEL)
}

pub(super) fn format_progress(list: &StickyNoteList) -> String {
    format!("{}/{} 已完成", list.done_count(), list.items.len())
}

/// 在无边框浮窗壳内创建 5 条可复用目标行、底部输入框与清理按钮（标题与关闭按钮由浮窗壳绘制）。
pub(super) unsafe fn populate_controls(
    hwnd: HWND,
    inst: HINSTANCE,
    dpi: i32,
    fonts: FontHandles,
    list: &StickyNoteList,
) {
    let make = |class, text: &str, style: u32, r: BoxRect, font: HFONT, id: i32| unsafe {
        spawn_child(
            hwnd,
            inst,
            font,
            dpi,
            &ChildSpec {
                class,
                text,
                style: WINDOW_STYLE(style),
                x: r.x,
                y: r.y,
                w: r.w,
                h: r.h,
                id,
            },
        )
    };
    let st_line = WS_CHILD.0 | WS_VISIBLE.0 | SS_NOPREFIX_VAL | SS_ENDELLIPSIS_VAL;
    let edit_style = WS_CHILD.0 | WS_VISIBLE.0 | WS_TABSTOP.0 | ES_AUTOHSCROLL as u32;
    let btn_style = WS_CHILD.0 | WS_VISIBLE.0 | WS_TABSTOP.0 | BS_OWNERDRAW as u32;

    make(
        "STATIC",
        "还没有今日小目标，在下方写一条吧",
        st_line,
        R_EMPTY,
        fonts.caption,
        ID_EMPTY_LABEL,
    );

    for idx in 0..MAX_STICKY_NOTES {
        let chk = make(
            "BUTTON",
            "",
            btn_style,
            row_check_rect(idx),
            fonts.body,
            ID_ROW_CHECK_BASE + idx as i32,
        );
        let del = make(
            "BUTTON",
            "×",
            btn_style,
            row_del_rect(idx),
            fonts.caption,
            ID_ROW_DEL_BASE + idx as i32,
        );
        unsafe {
            widgets::attach_widget(
                chk,
                WidgetKind::Checkbox {
                    bg: SurfaceRole::Card,
                },
                false,
            );
            widgets::attach_widget(
                del,
                WidgetKind::Push {
                    kind: ButtonKind::Secondary,
                    bg: SurfaceRole::Card,
                },
                false,
            );
        }
    }

    let input = make(
        "EDIT",
        "",
        edit_style,
        R_INPUT.edit_inner(),
        fonts.body,
        ID_NOTE_INPUT,
    );
    unsafe {
        set_cue_banner(input, "写下今天的一件小目标…");
        SendMessageW(input, EM_SETLIMITTEXT, Some(WPARAM(48)), Some(LPARAM(0)));
    }
    let add_btn = make("BUTTON", "添加", btn_style, R_ADD, fonts.body, ID_NOTE_ADD);
    make("STATIC", "", st_line, R_HINT, fonts.caption, ID_HINT_LABEL);
    let clear_btn = make(
        "BUTTON",
        "清理已完成",
        btn_style,
        R_CLEAR,
        fonts.body,
        ID_NOTE_CLEAR,
    );

    unsafe {
        widgets::attach_widget(
            add_btn,
            WidgetKind::Push {
                kind: ButtonKind::Primary,
                bg: SurfaceRole::Card,
            },
            false,
        );
        widgets::attach_widget(
            clear_btn,
            WidgetKind::Push {
                kind: ButtonKind::Secondary,
                bg: SurfaceRole::Window,
            },
            false,
        );
        sync_list_controls(hwnd, list);
    }
}

/// 将 `StickyNoteList` 同步到 5 行复选框、删除按钮与空态提示。
pub(super) unsafe fn sync_list_controls(hwnd: HWND, list: &StickyNoteList) {
    if let Ok(empty) = unsafe { GetDlgItem(Some(hwnd), ID_EMPTY_LABEL) } {
        unsafe {
            let _ = ShowWindow(
                empty,
                if list.items.is_empty() {
                    SW_SHOW
                } else {
                    SW_HIDE
                },
            );
        }
    }
    for idx in 0..MAX_STICKY_NOTES {
        let chk_id = ID_ROW_CHECK_BASE + idx as i32;
        let del_id = ID_ROW_DEL_BASE + idx as i32;
        if let Some(item) = list.items.get(idx) {
            if let Ok(chk) = unsafe { GetDlgItem(Some(hwnd), chk_id) } {
                let wide = to_wide(&item.text);
                unsafe {
                    let _ = SetWindowTextW(chk, PCWSTR(wide.as_ptr()));
                    SendMessageW(
                        chk,
                        BM_SETCHECK_MSG,
                        Some(WPARAM(usize::from(item.done))),
                        Some(LPARAM(0)),
                    );
                    let _ = ShowWindow(chk, SW_SHOW);
                    let _ = InvalidateRect(Some(chk), None, false);
                }
            }
            if let Ok(del) = unsafe { GetDlgItem(Some(hwnd), del_id) } {
                unsafe {
                    let _ = ShowWindow(del, SW_SHOW);
                    let _ = InvalidateRect(Some(del), None, false);
                }
            }
        } else {
            if let Ok(chk) = unsafe { GetDlgItem(Some(hwnd), chk_id) } {
                unsafe {
                    let _ = ShowWindow(chk, SW_HIDE);
                }
            }
            if let Ok(del) = unsafe { GetDlgItem(Some(hwnd), del_id) } {
                unsafe {
                    let _ = ShowWindow(del, SW_HIDE);
                }
            }
        }
    }
}

/// DPI 变化时按逻辑坐标重排全部子控件。
pub(super) unsafe fn apply_layout(hwnd: HWND, dpi: i32) {
    let fixed: [(i32, BoxRect); 5] = [
        (ID_EMPTY_LABEL, R_EMPTY),
        (ID_NOTE_INPUT, R_INPUT.edit_inner()),
        (ID_NOTE_ADD, R_ADD),
        (ID_HINT_LABEL, R_HINT),
        (ID_NOTE_CLEAR, R_CLEAR),
    ];
    for (id, r) in fixed {
        if let Ok(child) = unsafe { GetDlgItem(Some(hwnd), id) } {
            unsafe { move_child(child, dpi, r.x, r.y, r.w, r.h) };
        }
    }
    for idx in 0..MAX_STICKY_NOTES {
        if let Ok(chk) = unsafe { GetDlgItem(Some(hwnd), ID_ROW_CHECK_BASE + idx as i32) } {
            let r = row_check_rect(idx);
            unsafe { move_child(chk, dpi, r.x, r.y, r.w, r.h) };
        }
        if let Ok(del) = unsafe { GetDlgItem(Some(hwnd), ID_ROW_DEL_BASE + idx as i32) } {
            let r = row_del_rect(idx);
            unsafe { move_child(del, dpi, r.x, r.y, r.w, r.h) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::{
        floating_shell::{SHELL_HEADER_H, ShellHit, close_button_rect, hit_test},
        scale_dpi,
    };

    fn overlaps(a: BoxRect, b: BoxRect) -> bool {
        a.x < b.x + b.w && a.x + a.w > b.x && a.y < b.y + b.h && a.y + a.h > b.y
    }

    #[test]
    fn sticky_notes_layout_stays_within_client_below_header_and_never_overlaps() {
        let mut rects = vec![
            (ID_NOTE_INPUT, R_INPUT),
            (ID_NOTE_ADD, R_ADD),
            (ID_HINT_LABEL, R_HINT),
            (ID_NOTE_CLEAR, R_CLEAR),
        ];
        for idx in 0..MAX_STICKY_NOTES {
            rects.push((ID_ROW_CHECK_BASE + idx as i32, row_check_rect(idx)));
            rects.push((ID_ROW_DEL_BASE + idx as i32, row_del_rect(idx)));
        }
        for &(id, r) in &rects {
            assert!(
                r.x >= 0 && r.y >= SHELL_HEADER_H && r.x + r.w <= CLIENT_W && r.y + r.h <= CLIENT_H,
                "控件 {id} 越界或侵入顶部浮窗壳标题区：({},{},{},{})",
                r.x,
                r.y,
                r.w,
                r.h
            );
        }
        for i in 0..rects.len() {
            for j in (i + 1)..rects.len() {
                assert!(
                    !overlaps(rects[i].1, rects[j].1),
                    "控件 {} 与 {} 发生重叠",
                    rects[i].0,
                    rects[j].0
                );
            }
        }
        // 空态提示位于卡片内且不侵入顶部标题栏与底部输入区。
        const { assert!(R_EMPTY.y >= SHELL_HEADER_H && R_EMPTY.y + R_EMPTY.h <= DIVIDERS[0].y as i32) };
        // 顶部进度计数不侵入右上角关闭按钮。
        let (cx, cy, cw, ch) = close_button_rect(CLIENT_W);
        let close = BoxRect::new(cx, cy, cw, ch);
        assert!(!overlaps(R_COUNT, close));
        const { assert!(R_COUNT.y + R_COUNT.h <= SHELL_HEADER_H) };

        // 100% / 125% / 150% / 200% DPI 缩放下命中热区与控件边界回归校验。
        for dpi in [96, 120, 144, 192] {
            let scaled_w = scale_dpi(CLIENT_W, dpi);
            let scaled_h = scale_dpi(CLIENT_H, dpi);
            assert!(scale_dpi(cx + cw, dpi) <= scaled_w);
            assert!(scale_dpi(cy + ch, dpi) <= scale_dpi(SHELL_HEADER_H, dpi));
            assert_eq!(
                hit_test(
                    CLIENT_W,
                    dpi,
                    scale_dpi(cx + cw / 2, dpi),
                    scale_dpi(cy + ch / 2, dpi)
                ),
                ShellHit::Close
            );
            assert_eq!(
                hit_test(CLIENT_W, dpi, scale_dpi(24, dpi), scale_dpi(16, dpi)),
                ShellHit::Drag
            );
            assert_eq!(
                hit_test(
                    CLIENT_W,
                    dpi,
                    scale_dpi(R_CLEAR.x + 4, dpi),
                    scale_dpi(R_CLEAR.y + 4, dpi)
                ),
                ShellHit::Client
            );
            assert!(scale_dpi(R_CLEAR.x + R_CLEAR.w, dpi) <= scaled_w);
            assert!(scale_dpi(R_CLEAR.y + R_CLEAR.h, dpi) <= scaled_h);
        }
    }
}
