//! 调试窗口 Card 10「常用 CLI 快捷入口」按钮点击派发与回放文件选择。

use whisker_platform::debug::{DebugAction, DebugCliCommand};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    MB_ICONWARNING, MB_OK, MessageBoxW, SendMessageW, SetWindowTextW,
};
use windows::core::PCWSTR;

use crate::{to_wide, ui::file_dialog};

use super::catalog::{
    ID_CLI_BTN_BASE, ID_CLI_INST_START, ID_CLI_INST_STOP, ID_CLI_MICRO_BTN, ID_CLI_REPLAY_BROWSE,
    ID_CLI_REPLAY_BTN, ID_CLI_SAY_BTN, MICRO_IDS, SAY_KINDS,
};
use super::{CB_GETCURSEL_MSG, DEBUG_WIN, push_action};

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
pub(in crate::debug_window) unsafe fn handle_click(id: i32) -> bool {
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
