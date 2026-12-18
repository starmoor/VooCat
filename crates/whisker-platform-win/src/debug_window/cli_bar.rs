//! 调试窗口底部全宽卡片（Card 10）：常用 CLI 快捷入口构建、输入框描框几何与点击派发。

use whisker_platform::debug::{DebugAction, DebugCliCommand};
use whisker_render::ui::controls::ButtonKind;
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Gdi::HFONT;
use windows::Win32::UI::WindowsAndMessaging::{
    BS_OWNERDRAW, CBS_DROPDOWNLIST, ES_AUTOHSCROLL, MB_ICONWARNING, MB_OK, MessageBoxW,
    SendMessageW, SetWindowTextW, WINDOW_STYLE, WS_CHILD, WS_TABSTOP, WS_VISIBLE, WS_VSCROLL,
};
use windows::core::PCWSTR;

use crate::{
    to_wide,
    ui::{
        ChildSpec, SurfaceRole, UiFonts, file_dialog, set_cue_banner, spawn_child,
        widgets::{self, WidgetKind},
    },
};

use super::{
    CB_ADDSTRING_MSG, CB_GETCURSEL_MSG, CB_SETCURSEL_MSG, CtrlSet, DEBUG_WIN, paint::LRect,
    push_action,
};

const SS_NOPREFIX_VAL: u32 = 0x0080;
const SS_CENTERIMAGE_VAL: u32 = 0x0200;

pub(super) const ID_CLI_BTN_BASE: i32 = 4500;
pub(super) const ID_CLI_SAY_EDIT: i32 = 4520;
pub(super) const ID_CLI_SAY_BTN: i32 = 4521;
pub(super) const ID_CLI_MICRO_COMBO: i32 = 4522;
pub(super) const ID_CLI_MICRO_BTN: i32 = 4523;
pub(super) const ID_CLI_INST_EDIT: i32 = 4524;
pub(super) const ID_CLI_INST_START: i32 = 4525;
pub(super) const ID_CLI_INST_STOP: i32 = 4526;
pub(super) const ID_CLI_REPLAY_EDIT: i32 = 4527;
pub(super) const ID_CLI_REPLAY_BTN: i32 = 4528;
pub(super) const ID_CLI_SAY_KIND_COMBO: i32 = 4529;
pub(super) const ID_CLI_REPLAY_BROWSE: i32 = 4530;

const SIMPLE_BTNS: [(&str, i32, i32); 8] = [
    ("doctor", 20, 76),
    ("usage --summary", 102, 124),
    ("dump-terrain", 232, 102),
    ("导出 SVG", 340, 80),
    ("mod reload", 426, 92),
    ("llm ping", 524, 80),
    ("sim-onboard --replay", 610, 146),
    ("usage --tokens", 762, 124),
];

const SAY_KINDS: [(&str, &str); 3] = [
    ("普通", "passive"),
    ("互动", "interactive"),
    ("确认", "ack"),
];

/// 与 `whisker_core::behavior::MicroId` 对齐的微动作白名单。
const MICRO_IDS: [&str; 16] = [
    "ear_twitch",
    "scruff_struggle",
    "held_curl",
    "sneeze",
    "stumble",
    "tail_glance",
    "dream_kick",
    "keyboard_mash",
    "groom_pause",
    "ledge_dangle",
    "head_tilt",
    "slow_blink",
    "paw_shake",
    "ear_flatten",
    "tail_wrap",
    "nose_lick",
];

const R_SAY_EDIT: LRect = LRect::new(20, 795, 140, 22);
const R_SAY_KIND_COMBO: LRect = LRect::new(164, 795, 70, 22);
const R_MICRO_COMBO: LRect = LRect::new(314, 795, 126, 22);
const R_INST_EDIT: LRect = LRect::new(528, 795, 114, 22);
const R_REPLAY_EDIT: LRect = LRect::new(78, 823, 636, 22);

/// Card 10 中需要绘制圆角描边与焦点环的 3 个输入框逻辑外框。
pub(super) const CLI_EDIT_RECTS: [(i32, LRect); 3] = [
    (ID_CLI_SAY_EDIT, R_SAY_EDIT),
    (ID_CLI_INST_EDIT, R_INST_EDIT),
    (ID_CLI_REPLAY_EDIT, R_REPLAY_EDIT),
];

#[cfg(test)]
pub(super) const CLI_BUTTON_RECTS: [(&str, LRect); 14] = [
    ("doctor", LRect::new(20, 766, 76, 24)),
    ("usage --summary", LRect::new(102, 766, 124, 24)),
    ("dump-terrain", LRect::new(232, 766, 102, 24)),
    ("导出 SVG", LRect::new(340, 766, 80, 24)),
    ("mod reload", LRect::new(426, 766, 92, 24)),
    ("llm ping", LRect::new(524, 766, 80, 24)),
    ("sim-onboard --replay", LRect::new(610, 766, 146, 24)),
    ("usage --tokens", LRect::new(762, 766, 124, 24)),
    ("sim-say", LRect::new(238, 794, 68, 24)),
    ("sim-micro", LRect::new(444, 794, 76, 24)),
    ("instance start", LRect::new(646, 794, 96, 24)),
    ("instance stop", LRect::new(746, 794, 96, 24)),
    ("浏览…", LRect::new(718, 822, 70, 24)),
    ("replay", LRect::new(792, 822, 94, 24)),
];

pub(super) fn is_cli_edit_id(id: i32) -> bool {
    CLI_EDIT_RECTS.iter().any(|&(cid, _)| cid == id)
}

pub(super) fn cli_edit_rect(id: i32) -> Option<LRect> {
    CLI_EDIT_RECTS
        .iter()
        .find_map(|&(cid, r)| (cid == id).then_some(r))
}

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

/// 在滚动视口底部构建 Card 10「常用 CLI 快捷入口」的全部控件并回填句柄。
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
            LRect::new(20, 742, 420, 18),
            0,
        );
        for (i, &(label, x, w)) in SIMPLE_BTNS.iter().enumerate() {
            ctx.btn(
                body,
                label,
                LRect::new(x, 766, w, 24),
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
            LRect::new(238, 794, 68, 24),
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
            LRect::new(444, 794, 76, 24),
            ID_CLI_MICRO_BTN,
        );
        ctrls.cli_inst_edit = ctx.edit(body, R_INST_EDIT, ID_CLI_INST_EDIT, "实例 ID（可留空）");
        ctx.btn(
            body,
            "instance start",
            LRect::new(646, 794, 96, 24),
            ID_CLI_INST_START,
        );
        ctx.btn(
            body,
            "instance stop",
            LRect::new(746, 794, 96, 24),
            ID_CLI_INST_STOP,
        );
        let _ = ctx.ctrl(
            body,
            "STATIC",
            "回放文件",
            lbl_style,
            LRect::new(20, 824, 54, 20),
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
            LRect::new(718, 822, 70, 24),
            ID_CLI_REPLAY_BROWSE,
        );
        ctx.btn(
            body,
            "replay",
            LRect::new(792, 822, 94, 24),
            ID_CLI_REPLAY_BTN,
        );
    }
}

fn cli_handles() -> Option<(HWND, HWND, HWND, HWND, HWND)> {
    DEBUG_WIN
        .try_with(|slot| {
            let g = slot.try_borrow().ok()?;
            let c = g.as_ref()?.ctrls;
            Some((
                c.cli_say_edit,
                c.cli_say_kind_combo,
                c.cli_micro_combo,
                c.cli_inst_edit,
                c.cli_replay_edit,
            ))
        })
        .ok()
        .flatten()
}

/// 处理 Card 10 按钮点击事件；命中并已派发 `DebugAction::RunCli` 时返回 `true`。
pub(super) unsafe fn handle_click(id: i32) -> bool {
    let cmd = match id - ID_CLI_BTN_BASE {
        0 => DebugCliCommand::Doctor,
        1 => DebugCliCommand::UsageSummary,
        2 => DebugCliCommand::DumpTerrain,
        3 => DebugCliCommand::DumpTerrainSvg,
        4 => DebugCliCommand::ModReload,
        5 => DebugCliCommand::LlmPing,
        6 => DebugCliCommand::SimOnboardReplay,
        7 => DebugCliCommand::UsageTokens,
        _ => match id {
            ID_CLI_SAY_BTN => {
                let (text, kind_idx) = cli_handles()
                    .map(|(edit, combo, _, _, _)| unsafe {
                        (
                            crate::window_text(edit),
                            SendMessageW(combo, CB_GETCURSEL_MSG, Some(WPARAM(0)), Some(LPARAM(0)))
                                .0,
                        )
                    })
                    .unwrap_or_default();
                let kind = usize::try_from(kind_idx)
                    .ok()
                    .and_then(|i| SAY_KINDS.get(i).map(|&(_, k)| k))
                    .unwrap_or(SAY_KINDS[0].1)
                    .to_string();
                DebugCliCommand::SimSay {
                    text: text.trim().to_string(),
                    kind,
                }
            }
            ID_CLI_MICRO_BTN => {
                let idx = cli_handles()
                    .map(|(_, _, combo, _, _)| unsafe {
                        SendMessageW(combo, CB_GETCURSEL_MSG, Some(WPARAM(0)), Some(LPARAM(0))).0
                    })
                    .unwrap_or(0);
                let chosen = usize::try_from(idx)
                    .ok()
                    .and_then(|i| MICRO_IDS.get(i).copied())
                    .unwrap_or(MICRO_IDS[0]);
                DebugCliCommand::SimMicro {
                    id: chosen.to_string(),
                }
            }
            ID_CLI_INST_START => {
                let inst_id = cli_handles()
                    .map(|(_, _, _, h, _)| unsafe { crate::window_text(h) })
                    .unwrap_or_default()
                    .trim()
                    .to_string();
                DebugCliCommand::InstanceStart { id: inst_id }
            }
            ID_CLI_INST_STOP => {
                let inst_id = cli_handles()
                    .map(|(_, _, _, h, _)| unsafe { crate::window_text(h) })
                    .unwrap_or_default()
                    .trim()
                    .to_string();
                DebugCliCommand::InstanceStop { id: inst_id }
            }
            ID_CLI_REPLAY_BROWSE => {
                let owner = DEBUG_WIN
                    .try_with(|slot| slot.try_borrow().ok()?.as_ref().map(|w| w.hwnd))
                    .ok()
                    .flatten();
                let Some(owner) = owner else {
                    return true;
                };
                // SAFETY: 已释放 DEBUG_WIN 借用，模态文件选择框可安全重入消息循环。
                if let Some(picked) = unsafe {
                    file_dialog::pick_open_file(
                        owner,
                        "选择录制回放文件（.ndjson）",
                        "ndjson",
                        &[
                            ("录制回放文件 (*.ndjson)", "*.ndjson"),
                            ("所有文件 (*.*)", "*.*"),
                        ],
                    )
                } {
                    if !file_dialog::has_extension(&picked, "ndjson") {
                        let (m, t) = (
                            to_wide("请选择 .ndjson 格式的录制回放文件。"),
                            to_wide("无法选择"),
                        );
                        unsafe {
                            MessageBoxW(
                                (!owner.is_invalid()).then_some(owner),
                                PCWSTR(m.as_ptr()),
                                PCWSTR(t.as_ptr()),
                                MB_OK | MB_ICONWARNING,
                            );
                        }
                    } else if let Some(edit) = cli_handles().map(|(_, _, _, _, h)| h)
                        && !edit.is_invalid()
                    {
                        let wide = to_wide(&picked);
                        unsafe {
                            let _ = SetWindowTextW(edit, PCWSTR(wide.as_ptr()));
                        }
                    }
                }
                return true;
            }
            ID_CLI_REPLAY_BTN => {
                let path = cli_handles()
                    .map(|(_, _, _, _, h)| unsafe { crate::window_text(h) })
                    .unwrap_or_default()
                    .trim()
                    .to_string();
                DebugCliCommand::Replay { path }
            }
            _ => return false,
        },
    };
    push_action(DebugAction::RunCli(cmd));
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn overlaps(a: LRect, b: LRect) -> bool {
        a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
    }

    #[test]
    fn cli_bar_buttons_do_not_overlap_each_other() {
        assert_eq!(CLI_BUTTON_RECTS.len(), 14);
        for (i, &(la, a)) in CLI_BUTTON_RECTS.iter().enumerate() {
            assert!(a.w > 0 && a.h > 0, "按钮「{la}」宽高必须为正");
            for &(lb, b) in &CLI_BUTTON_RECTS[i + 1..] {
                assert!(!overlaps(a, b), "按钮「{la}」与「{lb}」重叠");
            }
        }
    }

    #[test]
    fn cli_bar_buttons_and_edits_do_not_overlap() {
        for &(eid, e) in &CLI_EDIT_RECTS {
            assert!(e.w > 0 && e.h > 0, "输入框 {eid} 宽高必须为正");
            for &(la, a) in &CLI_BUTTON_RECTS {
                assert!(!overlaps(a, e), "按钮「{la}」与输入框 {eid} 重叠");
            }
        }
    }

    #[test]
    fn cli_bar_simple_buttons_match_rect_table() {
        assert_eq!(
            CLI_BUTTON_RECTS[..SIMPLE_BTNS.len()].len(),
            SIMPLE_BTNS.len()
        );
        for (&(label, x, w), &(r_label, r)) in SIMPLE_BTNS.iter().zip(&CLI_BUTTON_RECTS) {
            assert_eq!(r_label, label);
            assert_eq!(r.x, x, "按钮「{label}」x 坐标漂移");
            assert_eq!(r.y, 766, "按钮「{label}」y 坐标漂移");
            assert_eq!(r.w, w, "按钮「{label}」宽度漂移");
            assert_eq!(r.h, 24, "按钮「{label}」高度漂移");
        }
    }

    #[test]
    fn cli_bar_edits_have_unique_ids_and_do_not_overlap() {
        for (i, &(id_a, a)) in CLI_EDIT_RECTS.iter().enumerate() {
            for &(id_b, b) in &CLI_EDIT_RECTS[i + 1..] {
                assert_ne!(id_a, id_b, "输入框控件 ID 重复：{id_a}");
                assert!(!overlaps(a, b), "输入框 {id_a} 与 {id_b} 重叠");
            }
        }
    }

    #[test]
    fn cli_bar_combos_are_valid_and_do_not_overlap() {
        let combos = [
            ("sim-say 档位", R_SAY_KIND_COMBO),
            ("sim-micro 动作", R_MICRO_COMBO),
        ];
        for (i, &(la, a)) in combos.iter().enumerate() {
            assert!(a.w > 0 && a.h > 0, "下拉「{la}」宽高必须为正");
            for &(lb, b) in &combos[i + 1..] {
                assert!(!overlaps(a, b), "下拉「{la}」与「{lb}」重叠");
            }
            for &(btn, r) in &CLI_BUTTON_RECTS {
                assert!(!overlaps(a, r), "下拉「{la}」与按钮「{btn}」重叠");
            }
            for &(eid, r) in &CLI_EDIT_RECTS {
                assert!(!overlaps(a, r), "下拉「{la}」与输入框 {eid} 重叠");
            }
        }
    }
}
