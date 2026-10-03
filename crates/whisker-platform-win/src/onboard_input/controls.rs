//! 首次开箱输入浮窗的 Win32 控件构建、文本读写与命令回调辅助函数。

use super::*;

pub(super) unsafe fn toggle_custom_fields(win: &OnboardWindow, show: bool) {
    let cmd = if show { SW_SHOWNORMAL } else { SW_HIDE };
    for h in [win.url_label, win.url_edit, win.model_label, win.model_edit] {
        let _ = unsafe { ShowWindow(h, cmd) };
    }
    let _ = unsafe { ShowWindow(win.console_btn, if show { SW_HIDE } else { SW_SHOWNORMAL }) };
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
    let class_w = to_wide(class);
    let text_w = to_wide(text);
    let style = windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(
        WS_CHILD.0 | WS_VISIBLE.0 | extra_style,
    );
    let ctrl = unsafe {
        CreateWindowExW(
            Default::default(),
            PCWSTR(class_w.as_ptr()),
            PCWSTR(text_w.as_ptr()),
            style,
            x,
            y,
            w,
            h,
            Some(parent),
            Some(HMENU(id as *mut core::ffi::c_void)),
            Some(hinst),
            None,
        )
        .unwrap_or_default()
    };
    if !ctrl.is_invalid() && !font.is_invalid() {
        unsafe {
            SendMessageW(
                ctrl,
                WM_SETFONT,
                Some(WPARAM(font.0 as usize)),
                Some(LPARAM(1)),
            );
        }
    }
    ctrl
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
    if hwnd.is_invalid() {
        return String::new();
    }
    // SAFETY: 读取同进程控件文本。
    unsafe {
        let len = GetWindowTextLengthW(hwnd);
        if len <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; len as usize + 1];
        let copied = GetWindowTextW(hwnd, &mut buf).max(0) as usize;
        String::from_utf16_lossy(&buf[..copied])
    }
}

pub(super) fn push_action(action: OnboardUiAction) {
    ACTIONS.with(|q| q.borrow_mut().push(action));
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
            let kind = WINDOW.with(|c| c.borrow().as_ref().map(|w| w.kind));
            match kind {
                Some(ActiveKind::Nameplate) => push_action(OnboardUiAction::NameSkip),
                Some(ActiveKind::Call) => push_action(OnboardUiAction::CallSkip),
                None => {}
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            ONBOARD_HWND.store(0, Ordering::Relaxed);
            if let Some(win) = WINDOW.with(|c| c.borrow_mut().take())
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
    let kind = WINDOW.with(|c| c.borrow().as_ref().map(|w| w.kind));
    match id {
        ID_NAME_EDIT => {
            if code == EN_SETFOCUS {
                push_action(OnboardUiAction::NameFocus);
            } else if code == EN_CHANGE {
                let edit = WINDOW.with(|c| c.borrow().as_ref().map(|w| w.name_edit));
                if let Some(edit) = edit {
                    push_action(OnboardUiAction::NameChanged(get_text(edit)));
                }
            }
        }
        id if id == IDOK.0 as isize && code == BN_CLICKED => match kind {
            Some(ActiveKind::Nameplate) => {
                let edit = WINDOW.with(|c| c.borrow().as_ref().map(|w| w.name_edit));
                if let Some(edit) = edit {
                    push_action(OnboardUiAction::NameConfirm(get_text(edit)));
                }
            }
            Some(ActiveKind::Call) => {
                let handles = WINDOW.with(|c| {
                    c.borrow()
                        .as_ref()
                        .map(|w| (w.planet_combo, w.key_edit, w.url_edit, w.model_edit))
                });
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
            let handles = WINDOW.with(|c| {
                c.borrow().as_ref().map(|w| {
                    (
                        w.planet_combo,
                        w.console_btn,
                        w.url_label,
                        w.url_edit,
                        w.model_label,
                        w.model_edit,
                    )
                })
            });
            if let Some((combo, console_btn, ul, ue, ml, me)) = handles {
                // SAFETY: 句柄有效，无 RefCell 借用跨越 Win32 调用。
                let sel = unsafe {
                    SendMessageW(combo, CB_GETCURSEL, Some(WPARAM(0)), Some(LPARAM(0))).0
                };
                let is_custom = sel == 2;
                let cmd = if is_custom { SW_SHOWNORMAL } else { SW_HIDE };
                unsafe {
                    for h in [ul, ue, ml, me] {
                        let _ = ShowWindow(h, cmd);
                    }
                    let _ =
                        ShowWindow(console_btn, if is_custom { SW_HIDE } else { SW_SHOWNORMAL });
                }
            }
        }
        ID_CONSOLE_BTN if code == BN_CLICKED => {
            let combo = WINDOW.with(|c| c.borrow().as_ref().map(|w| w.planet_combo));
            if let Some(combo) = combo {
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
