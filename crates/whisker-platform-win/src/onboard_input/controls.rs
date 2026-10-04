//! 首次开箱输入浮窗的 Win32 控件构建、文本读写与命令回调辅助函数。

use super::*;

unsafe fn show_custom_fields(console_btn: HWND, fields: [HWND; 4], show: bool) {
    let cmd = if show { SW_SHOWNORMAL } else { SW_HIDE };
    for h in fields {
        let _ = unsafe { ShowWindow(h, cmd) };
    }
    let _ = unsafe { ShowWindow(console_btn, if show { SW_HIDE } else { SW_SHOWNORMAL }) };
}

pub(super) unsafe fn toggle_custom_fields(win: &OnboardWindow, show: bool) {
    unsafe {
        show_custom_fields(
            win.console_btn,
            [win.url_label, win.url_edit, win.model_label, win.model_edit],
            show,
        );
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) unsafe fn child(
    parent: HWND,
    hinst: HINSTANCE,
    font: HFONT,
    class: &str,
    text: &str,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    extra_style: u32,
    id: isize,
) -> HWND {
    let style = WINDOW_STYLE(WS_CHILD.0 | WS_VISIBLE.0 | extra_style);
    unsafe { crate::create_child_control(parent, hinst, font, class, text, style, x, y, w, h, id) }
}

pub(super) fn set_text(hwnd: HWND, text: &str) {
    if hwnd.is_invalid() {
        return;
    }
    let wide = to_wide(text);
    // SAFETY: 控件句柄有效，wide 以 0 结尾。
    unsafe {
        let _ = SetWindowTextW(hwnd, PCWSTR(wide.as_ptr()));
    }
}

pub(super) fn get_text(hwnd: HWND) -> String {
    // SAFETY: 读取同进程控件文本。
    unsafe { crate::window_text(hwnd) }
}

pub(super) fn push_action(action: OnboardUiAction) {
    let _ = ACTIONS.try_with(|q| q.try_borrow_mut().map(|mut g| g.push(action)));
}

fn open_console_url(sel: isize) {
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

pub(super) unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match msg {
        WM_COMMAND => {
            let id = (wparam.0 & 0xFFFF) as isize;
            let code = ((wparam.0 >> 16) & 0xFFFF) as u32;
            handle_command(id, code);
            LRESULT(0)
        }
        WM_CLOSE => {
            match with_window(|w| w.kind) {
                Some(ActiveKind::Nameplate) => push_action(OnboardUiAction::NameSkip),
                Some(ActiveKind::Call) => push_action(OnboardUiAction::CallSkip),
                None => {}
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            ONBOARD_HWND.store(0, Ordering::Relaxed);
            let old = WINDOW
                .try_with(|c| c.try_borrow_mut().ok().and_then(|mut g| g.take()))
                .ok()
                .flatten();
            if let Some(win) = old
                && !win.font.is_invalid()
            {
                // SAFETY: 窗口已销毁，释放关联字体句柄。
                unsafe {
                    let _ = DeleteObject(win.font.into());
                }
            }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }));
    res.unwrap_or_else(|_| unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) })
}

pub(super) fn handle_command(id: isize, code: u32) {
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
        id if id == IDOK.0 as isize && code == BN_CLICKED => match kind {
            Some(ActiveKind::Nameplate) => {
                if let Some(edit) = with_window(|w| w.name_edit) {
                    push_action(OnboardUiAction::NameConfirm(get_text(edit)));
                }
            }
            Some(ActiveKind::Call) => {
                let handles =
                    with_window(|w| (w.planet_combo, w.key_edit, w.url_edit, w.model_edit));
                if let Some((combo, key_edit, url_edit, model_edit)) = handles {
                    // SAFETY: 句柄有效。
                    let sel = unsafe {
                        SendMessageW(combo, CB_GETCURSEL, Some(WPARAM(0)), Some(LPARAM(0))).0
                    };
                    let planet = match sel {
                        1 => "deepseek",
                        2 => "custom",
                        _ => "glm",
                    }
                    .to_string();
                    push_action(OnboardUiAction::CallSubmit {
                        planet,
                        key: get_text(key_edit),
                        base_url: get_text(url_edit),
                        model: get_text(model_edit),
                    });
                }
            }
            None => {}
        },
        id if id == IDCANCEL.0 as isize && code == BN_CLICKED => match kind {
            Some(ActiveKind::Nameplate) => push_action(OnboardUiAction::NameSkip),
            Some(ActiveKind::Call) => push_action(OnboardUiAction::CallSkip),
            None => {}
        },
        ID_PLANET_COMBO if code == CBN_SELCHANGE => {
            let handles = with_window(|w| {
                (
                    w.planet_combo,
                    w.console_btn,
                    [w.url_label, w.url_edit, w.model_label, w.model_edit],
                )
            });
            if let Some((combo, console_btn, fields)) = handles {
                // SAFETY: 句柄有效，无 RefCell 借用跨越 Win32 调用。
                let sel = unsafe {
                    SendMessageW(combo, CB_GETCURSEL, Some(WPARAM(0)), Some(LPARAM(0))).0
                };
                unsafe {
                    show_custom_fields(console_btn, fields, sel == 2);
                }
            }
        }
        ID_CONSOLE_BTN if code == BN_CLICKED => {
            if let Some(combo) = with_window(|w| w.planet_combo) {
                // SAFETY: 句柄有效。
                let sel = unsafe {
                    SendMessageW(combo, CB_GETCURSEL, Some(WPARAM(0)), Some(LPARAM(0))).0
                };
                open_console_url(sel);
            }
        }
        ID_CALL_KEEP if code == BN_CLICKED => push_action(OnboardUiAction::CallKeep),
        _ => {}
    }
}
