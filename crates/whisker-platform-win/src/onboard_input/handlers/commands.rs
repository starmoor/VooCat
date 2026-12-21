//! 首次开箱输入浮窗的命令分派、焦点环更新及外链打开。
//! 子模块导航：召唤幕模型与服务商交互 `call_actions`、档案幕品种与月龄交互 `note_actions`。

use windows::Win32::UI::Shell::ShellExecuteW;

use crate::ui::{invalidate_logical, segmented};

use super::super::call_layout::{KEY_INPUT, Rect2, URL_INPUT, model_row};
use super::super::note_layout::NOTE_AGE_INPUT;
use super::super::*;

mod call_actions;
mod note_actions;
use call_actions::{handle_fetch_models, handle_pick_model, handle_planet_change};
use note_actions::{handle_note_age_blur, handle_note_age_change, handle_pick_breed};

pub(super) fn get_text(hwnd: HWND) -> String {
    // SAFETY: 读取同进程控件文本。
    unsafe { crate::window_text(hwnd) }
}

pub(super) fn push_action(action: OnboardUiAction) {
    let _ = ACTIONS.try_with(|q| q.try_borrow_mut().map(|mut g| g.push(action)));
}

pub(super) const fn planet_name(sel: usize) -> &'static str {
    match sel {
        0 => "deepseek",
        1 => "glm",
        2 => "custom",
        _ => "deepseek",
    }
}

fn open_console_url(sel: usize) {
    let url = match sel {
        0 => "https://platform.deepseek.com/api_keys",
        1 => "https://open.bigmodel.cn/usercenter/apikeys",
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

fn input_rect_for_id(id: i32, custom: bool) -> Option<Rect2> {
    match id {
        ID_NOTE_AGE_EDIT => Some(NOTE_AGE_INPUT),
        ID_KEY_EDIT => Some(KEY_INPUT),
        ID_URL_EDIT => Some(URL_INPUT),
        ID_MODEL_EDIT => Some(model_row(custom).input),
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
        (prev != next).then_some((w.dpi, w.custom, prev, next))
    })
    .flatten();
    if let Some((dpi, custom, prev, next)) = changed {
        for target in [prev, next] {
            if let Some(r) = input_rect_for_id(target, custom) {
                unsafe { invalidate_logical(hwnd, dpi, r.x - 5, r.y - 5, r.w + 10, r.h + 10) };
            }
        }
    }
}

pub(super) fn handle_command(hwnd: HWND, id: i32, code: u32) {
    if matches!(
        id,
        ID_NOTE_AGE_EDIT | ID_KEY_EDIT | ID_URL_EDIT | ID_MODEL_EDIT
    ) {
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
                    let sel = unsafe { segmented::get_sel(seg) };
                    push_action(OnboardUiAction::CallSubmit {
                        planet: planet_name(sel).to_string(),
                        key: get_text(key_edit),
                        base_url: get_text(url_edit),
                        model: get_text(model_edit),
                    });
                }
            }
            Some(ActiveKind::Package) => {
                handle_note_age_blur();
                push_action(OnboardUiAction::NoteConfirm);
            }
            None => {}
        },
        x if x == IDCANCEL.0 && code == BN_CLICKED => match kind {
            Some(ActiveKind::Nameplate) => push_action(OnboardUiAction::NameSkip),
            Some(ActiveKind::Call) => push_action(OnboardUiAction::CallSkip),
            Some(ActiveKind::Package) | None => {}
        },
        ID_NOTE_SHUFFLE_BTN if code == BN_CLICKED => push_action(OnboardUiAction::NoteShuffle),
        ID_NOTE_CONFIRM_BTN if code == BN_CLICKED => {
            handle_note_age_blur();
            push_action(OnboardUiAction::NoteConfirm);
        }
        ID_NOTE_BREED_BTN if code == BN_CLICKED => handle_pick_breed(hwnd),
        ID_NOTE_AGE_EDIT if code == EN_CHANGE => handle_note_age_change(),
        ID_NOTE_AGE_EDIT if code == EN_KILLFOCUS => handle_note_age_blur(),
        ID_PLANET_SEG if code == CBN_SELCHANGE => handle_planet_change(hwnd),
        ID_MODEL_FETCH_BTN if code == BN_CLICKED => handle_fetch_models(hwnd),
        ID_MODEL_PICK_BTN if code == BN_CLICKED => handle_pick_model(hwnd),
        ID_CONSOLE_BTN if code == BN_CLICKED => {
            if let Some(seg) = with_window(|w| w.planet_seg) {
                open_console_url(unsafe { segmented::get_sel(seg) });
            }
        }
        ID_CALL_KEEP if code == BN_CLICKED => push_action(OnboardUiAction::CallKeep),
        _ => {}
    }
}
