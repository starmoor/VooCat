//! 首次开箱输入浮窗的命令分派、焦点环更新、服务商切换与外链打开。

use windows::Win32::UI::Shell::ShellExecuteW;

use crate::ui::{invalidate_logical, segmented};

use super::super::call_layout::{KEY_INPUT, MODEL_INPUT, Rect2, URL_INPUT};
use super::super::controls::{apply_layout, show_custom_fields, snapshot_handles};
use super::super::*;
use super::refresh_call_backdrop;

fn get_text(hwnd: HWND) -> String {
    // SAFETY: 读取同进程控件文本。
    unsafe { crate::window_text(hwnd) }
}

pub(super) fn push_action(action: OnboardUiAction) {
    let _ = ACTIONS.try_with(|q| q.try_borrow_mut().map(|mut g| g.push(action)));
}

fn open_console_url(sel: usize) {
    let url = match sel {
        0 => "https://open.bigmodel.cn/usercenter/apikeys",
        1 => "https://platform.deepseek.com/api_keys",
        _ => return,
    };
    let op = to_wide("open");
    let target = to_wide(url);
    // SAFETY: 用系统默认浏览器打开公开的 HTTPS 控制台网址。
    unsafe {
        let _ = ShellExecuteW(
            None,
            PCWSTR(op.as_ptr()),
            PCWSTR(target.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
}

fn input_rect_for_id(id: i32) -> Option<Rect2> {
    match id {
        ID_KEY_EDIT => Some(KEY_INPUT),
        ID_URL_EDIT => Some(URL_INPUT),
        ID_MODEL_EDIT => Some(MODEL_INPUT),
        _ => None,
    }
}

fn update_focus_ring(hwnd: HWND, id: i32, gained: bool) {
    let changed = with_window_mut(|w| {
        let prev = w.focused_id;
        let next = if gained {
            id
        } else if prev == id {
            0
        } else {
            prev
        };
        w.focused_id = next;
        (prev != next).then_some((w.dpi, prev, next))
    })
    .flatten();
    if let Some((dpi, prev, next)) = changed {
        for target in [prev, next] {
            if let Some(r) = input_rect_for_id(target) {
                unsafe { invalidate_logical(hwnd, dpi, r.x - 5, r.y - 5, r.w + 10, r.h + 10) };
            }
        }
    }
}

pub(super) fn handle_command(hwnd: HWND, id: i32, code: u32) {
    if matches!(id, ID_KEY_EDIT | ID_URL_EDIT | ID_MODEL_EDIT) {
        if code == EN_SETFOCUS {
            update_focus_ring(hwnd, id, true);
        } else if code == EN_KILLFOCUS {
            update_focus_ring(hwnd, id, false);
        }
    }
    let kind = with_window(|w| w.kind);
    match id {
        ID_NAME_EDIT => {
            if code == EN_SETFOCUS {
                push_action(OnboardUiAction::NameFocus);
            } else if code == EN_CHANGE
                && let Some(edit) = with_window(|w| w.name_edit)
            {
                push_action(OnboardUiAction::NameChanged(get_text(edit)));
            }
        }
        x if x == IDOK.0 && code == BN_CLICKED => match kind {
            Some(ActiveKind::Nameplate) => {
                if let Some(edit) = with_window(|w| w.name_edit) {
                    push_action(OnboardUiAction::NameConfirm(get_text(edit)));
                }
            }
            Some(ActiveKind::Call) => {
                let handles = with_window(|w| (w.planet_seg, w.key_edit, w.url_edit, w.model_edit));
                if let Some((seg, key_edit, url_edit, model_edit)) = handles {
                    let planet = match unsafe { segmented::get_sel(seg) } {
                        1 => "deepseek",
                        2 => "custom",
                        _ => "glm",
                    };
                    push_action(OnboardUiAction::CallSubmit {
                        planet: planet.to_string(),
                        key: get_text(key_edit),
                        base_url: get_text(url_edit),
                        model: get_text(model_edit),
                    });
                }
            }
            None => {}
        },
        x if x == IDCANCEL.0 && code == BN_CLICKED => match kind {
            Some(ActiveKind::Nameplate) => push_action(OnboardUiAction::NameSkip),
            Some(ActiveKind::Call) => push_action(OnboardUiAction::CallSkip),
            None => {}
        },
        ID_PLANET_SEG if code == CBN_SELCHANGE => handle_planet_change(hwnd),
        ID_CONSOLE_BTN if code == BN_CLICKED => {
            if let Some(seg) = with_window(|w| w.planet_seg) {
                open_console_url(unsafe { segmented::get_sel(seg) });
            }
        }
        ID_CALL_KEEP if code == BN_CLICKED => push_action(OnboardUiAction::CallKeep),
        _ => {}
    }
}

fn handle_planet_change(hwnd: HWND) {
    let Some(seg) = with_window(|w| w.planet_seg) else {
        return;
    };
    let custom = unsafe { segmented::get_sel(seg) } == 2;
    let updated = with_window_mut(|w| {
        if w.custom == custom {
            None
        } else {
            w.custom = custom;
            w.backdrop = None;
            w.last_call_frame = None;
            Some((w.dpi, snapshot_handles(w)))
        }
    })
    .flatten();
    if let Some((dpi, handles)) = updated {
        unsafe {
            show_custom_fields(
                handles.console_btn,
                [handles.url_edit, handles.model_edit],
                custom,
            );
            apply_layout(&handles, dpi, None);
            let mut wr = RECT::default();
            let _ = GetWindowRect(hwnd, &mut wr);
            let (cw, ch) = client_size(ActiveKind::Call, custom);
            let (ow, oh) =
                outer_size_for_client(cw, ch, WIN_STYLE, win_ex_style(ActiveKind::Call), dpi);
            let work = work_area_for_point(wr.left, wr.bottom);
            let (nx, ny) = clamp_to_work(wr.left, wr.bottom.saturating_sub(oh), ow, oh, work);
            let _ = SetWindowPos(hwnd, None, nx, ny, ow, oh, SWP_NOZORDER | SWP_NOACTIVATE);
            apply_call_round_region(hwnd, ow, oh, dpi);
            refresh_call_backdrop(hwnd);
        }
    }
}
