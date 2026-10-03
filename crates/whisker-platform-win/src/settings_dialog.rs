//! 原生 Win32 设置面板：不嵌 WebView、不开端口，管理大模型、音量、开机自启、定时提醒与多实例。

use std::{cell::RefCell, io, mem::size_of};

use whisker_platform::settings::{NewReminder, SettingsPatch, SettingsView};
use windows::Win32::Foundation::{
    ERROR_CLASS_ALREADY_EXISTS, GetLastError, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    COLOR_BTNFACE, CreateFontW, DEFAULT_CHARSET, DeleteObject, FONT_CLIP_PRECISION,
    FONT_OUTPUT_PRECISION, FONT_QUALITY, FW_NORMAL, HBRUSH, HFONT, HGDIOBJ,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::PCWSTR;

use crate::{to_io, to_wide};

const DIALOG_CLASS: &str = "VooCatSettingsDialog";
const BM_GETCHECK_MSG: u32 = 0x00F0;
const BM_SETCHECK_MSG: u32 = 0x00F1;
const BST_CHECKED_VAL: usize = 1;
const CB_ADDSTRING_MSG: u32 = 0x0143;
const CB_GETCURSEL_MSG: u32 = 0x0147;
const CB_SETCURSEL_MSG: u32 = 0x014E;
const LB_ADDSTRING_MSG: u32 = 0x0180;
const LB_DELETESTRING_MSG: u32 = 0x0182;
const LB_GETCURSEL_MSG: u32 = 0x0188;

const ID_LLM_ENABLED: i32 = 101;
const ID_LLM_PROVIDER: i32 = 102;
const ID_LLM_MODEL: i32 = 103;
const ID_LLM_BASE_URL: i32 = 104;
const ID_LLM_KEY: i32 = 105;
const ID_VOLUME: i32 = 201;
const ID_MUTED: i32 = 202;
const ID_AUTOSTART: i32 = 203;
const ID_REM_LIST: i32 = 301;
const ID_REM_TEXT: i32 = 302;
const ID_REM_EVERY: i32 = 303;
const ID_REM_WINDOW: i32 = 304;
const ID_REM_ADD: i32 = 305;
const ID_REM_DEL: i32 = 306;
const ID_INST_LIST: i32 = 401;
const ID_INST_NEW: i32 = 402;
const ID_INST_STOP: i32 = 403;
/// 使用 Win32 标准 IDOK / IDCANCEL，配合 IsDialogMessageW 原生支持回车保存与 Esc 取消。
const ID_SAVE: i32 = 1;
const ID_CANCEL: i32 = 2;
const BN_CLICKED_CODE: u32 = 0;

enum ReminderSlot {
    Existing(String),
    Added(NewReminder),
}

struct DialogState {
    done: bool,
    saved: Option<SettingsPatch>,
    reminders: Vec<ReminderSlot>,
    remove_reminder_ids: Vec<String>,
    instance_ids: Vec<String>,
    start_new_instance: bool,
    stop_instance_ids: Vec<String>,
}

thread_local! {
    static ACTIVE: RefCell<Option<DialogState>> = const { RefCell::new(None) };
}

/// 保证无论正常关闭还是中途出错，窗口、字体与 ACTIVE 状态都成对清理，永不永久锁死设置入口。
struct DialogGuard {
    hwnd: HWND,
    font: HFONT,
}

impl Drop for DialogGuard {
    fn drop(&mut self) {
        unsafe {
            if !self.hwnd.is_invalid() {
                let _ = DestroyWindow(self.hwnd);
            }
            if !self.font.is_invalid() {
                let _ = DeleteObject(HGDIOBJ(self.font.0));
            }
        }
        let _ = ACTIVE.try_with(|slot| {
            let _ = slot.try_borrow_mut().map(|mut g| g.take());
        });
    }
}

/// 打开模态设置面板。用户点保存返回变更集，取消或关闭返回 None。
pub fn show(view: &SettingsView) -> io::Result<Option<SettingsPatch>> {
    // 防止重入。
    if ACTIVE.with(|slot| slot.borrow().is_some()) {
        return Ok(None);
    }
    let class = to_wide(DIALOG_CLASS);
    let title = to_wide("VooCat 设置");
    // SAFETY: 窗口、字体与全局状态由 DialogGuard 统一负责成对销毁。
    unsafe {
        let instance = GetModuleHandleW(None).map_err(to_io)?;
        register_class(&class, HINSTANCE(instance.0))?;
        let mut work = RECT::default();
        let _ = SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some((&mut work as *mut RECT).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
        let width = 520;
        let height = 560;
        let x = work.left + ((work.right - work.left) - width).max(0) / 2;
        let y = work.top + ((work.bottom - work.top) - height).max(0) / 2;

        ACTIVE.with(|slot| {
            *slot.borrow_mut() = Some(DialogState {
                done: false,
                saved: None,
                reminders: view
                    .reminders
                    .iter()
                    .map(|r| ReminderSlot::Existing(r.id.clone()))
                    .collect(),
                remove_reminder_ids: Vec::new(),
                instance_ids: view.instances.iter().map(|i| i.id.clone()).collect(),
                start_new_instance: false,
                stop_instance_ids: Vec::new(),
            });
        });
        let mut guard = DialogGuard {
            hwnd: HWND::default(),
            font: HFONT::default(),
        };

        let hwnd = CreateWindowExW(
            WS_EX_DLGMODALFRAME | WS_EX_TOPMOST,
            PCWSTR(class.as_ptr()),
            PCWSTR(title.as_ptr()),
            WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_VISIBLE,
            x,
            y,
            width,
            height,
            None,
            None,
            Some(HINSTANCE(instance.0)),
            None,
        )
        .map_err(to_io)?;
        guard.hwnd = hwnd;

        let font = create_ui_font();
        guard.font = font;
        populate_controls(hwnd, HINSTANCE(instance.0), font, view);
        let _ = SetForegroundWindow(hwnd);

        let mut msg = MSG::default();
        while !ACTIVE.with(|slot| slot.borrow().as_ref().is_none_or(|s| s.done)) {
            let ret = GetMessageW(&mut msg, None, 0, 0);
            if ret.0 == 0 {
                // 把 WM_QUIT 原样放回队列，避免吞掉外层主循环的退出消息。
                PostQuitMessage(msg.wParam.0 as i32);
                break;
            }
            if ret.0 < 0 {
                break;
            }
            if !IsDialogMessageW(hwnd, &msg).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        let saved = ACTIVE.with(|slot| slot.borrow_mut().take().and_then(|s| s.saved));
        drop(guard);
        Ok(saved)
    }
}

unsafe fn populate_controls(hwnd: HWND, inst: HINSTANCE, font: HFONT, view: &SettingsView) {
    let label = |text: &str, x: i32, y: i32, w: i32, h: i32| unsafe {
        add_control(
            hwnd,
            inst,
            font,
            "STATIC",
            text,
            WS_CHILD | WS_VISIBLE,
            x,
            y,
            w,
            h,
            0,
        );
    };
    let edit = |text: &str, x: i32, y: i32, w: i32, h: i32, id: i32, extra: u32| unsafe {
        add_control(
            hwnd,
            inst,
            font,
            "EDIT",
            text,
            WS_CHILD | WS_VISIBLE | WS_BORDER | WS_TABSTOP | WINDOW_STYLE(extra),
            x,
            y,
            w,
            h,
            id,
        );
    };
    let button = |text: &str, x: i32, y: i32, w: i32, h: i32, id: i32, style: u32| unsafe {
        add_control(
            hwnd,
            inst,
            font,
            "BUTTON",
            text,
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE(style),
            x,
            y,
            w,
            h,
            id,
        )
    };

    // 1. 大模型设置
    label("大模型设置", 16, 12, 120, 20);
    let chk_llm = button(
        "启用大模型",
        16,
        36,
        110,
        22,
        ID_LLM_ENABLED,
        BS_AUTOCHECKBOX as u32,
    );
    if view.llm_enabled {
        unsafe {
            SendMessageW(
                chk_llm,
                BM_SETCHECK_MSG,
                Some(WPARAM(BST_CHECKED_VAL)),
                None,
            );
        }
    }
    label("服务商", 140, 38, 52, 20);
    let combo = unsafe {
        add_control(
            hwnd,
            inst,
            font,
            "COMBOBOX",
            "",
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE(CBS_DROPDOWNLIST as u32),
            195,
            34,
            110,
            100,
            ID_LLM_PROVIDER,
        )
    };
    for name in ["glm", "deepseek"] {
        let w = to_wide(name);
        unsafe {
            SendMessageW(
                combo,
                CB_ADDSTRING_MSG,
                None,
                Some(LPARAM(w.as_ptr() as isize)),
            );
        }
    }
    let prov_idx = if view.llm_provider.eq_ignore_ascii_case("deepseek") {
        1
    } else {
        0
    };
    unsafe {
        SendMessageW(combo, CB_SETCURSEL_MSG, Some(WPARAM(prov_idx)), None);
    }

    label("模型", 320, 38, 40, 20);
    edit(
        &view.llm_model,
        362,
        35,
        130,
        22,
        ID_LLM_MODEL,
        ES_AUTOHSCROLL as u32,
    );
    label("接口地址", 16, 68, 64, 20);
    edit(
        &view.llm_base_url,
        84,
        65,
        408,
        22,
        ID_LLM_BASE_URL,
        ES_AUTOHSCROLL as u32,
    );
    let key_label = if view.llm_has_key {
        "新密钥（留空保留原密钥）"
    } else {
        "API 密钥"
    };
    label(key_label, 16, 98, 160, 20);
    edit(
        "",
        180,
        95,
        312,
        22,
        ID_LLM_KEY,
        (ES_AUTOHSCROLL | ES_PASSWORD) as u32,
    );

    // 2. 音量与开机自启
    label("音量 (0-100)", 16, 136, 90, 20);
    edit(
        &view.volume.to_string(),
        108,
        133,
        64,
        22,
        ID_VOLUME,
        ES_NUMBER as u32,
    );
    let chk_mute = button("静音", 188, 135, 72, 22, ID_MUTED, BS_AUTOCHECKBOX as u32);
    if view.muted {
        unsafe {
            SendMessageW(
                chk_mute,
                BM_SETCHECK_MSG,
                Some(WPARAM(BST_CHECKED_VAL)),
                None,
            );
        }
    }
    let chk_auto = button(
        "开机自动启动",
        280,
        135,
        140,
        22,
        ID_AUTOSTART,
        BS_AUTOCHECKBOX as u32,
    );
    if view.autostart {
        unsafe {
            SendMessageW(
                chk_auto,
                BM_SETCHECK_MSG,
                Some(WPARAM(BST_CHECKED_VAL)),
                None,
            );
        }
    }

    // 3. 定时提醒
    label("定时提醒", 16, 172, 120, 20);
    let rem_list = unsafe {
        add_control(
            hwnd,
            inst,
            font,
            "LISTBOX",
            "",
            WS_CHILD | WS_VISIBLE | WS_BORDER | WS_VSCROLL | WS_TABSTOP,
            16,
            195,
            396,
            100,
            ID_REM_LIST,
        )
    };
    for rem in &view.reminders {
        let line = match &rem.window {
            Some(win) => format!("{}  每 {} 分钟  ({})", rem.text, rem.every_minutes, win),
            None => format!("{}  每 {} 分钟", rem.text, rem.every_minutes),
        };
        let w = to_wide(&line);
        unsafe {
            SendMessageW(
                rem_list,
                LB_ADDSTRING_MSG,
                None,
                Some(LPARAM(w.as_ptr() as isize)),
            );
        }
    }
    button(
        "删除选中",
        420,
        195,
        72,
        26,
        ID_REM_DEL,
        BS_PUSHBUTTON as u32,
    );
    label("新提醒", 16, 304, 48, 20);
    edit("", 66, 301, 175, 22, ID_REM_TEXT, ES_AUTOHSCROLL as u32);
    label("分钟", 246, 304, 34, 20);
    edit("45", 282, 301, 44, 22, ID_REM_EVERY, ES_NUMBER as u32);
    edit("", 332, 301, 80, 22, ID_REM_WINDOW, ES_AUTOHSCROLL as u32);
    button("添加", 420, 300, 72, 24, ID_REM_ADD, BS_PUSHBUTTON as u32);

    // 4. 实例管理
    label("实例管理", 16, 340, 120, 20);
    let inst_list = unsafe {
        add_control(
            hwnd,
            inst,
            font,
            "LISTBOX",
            "",
            WS_CHILD | WS_VISIBLE | WS_BORDER | WS_VSCROLL | WS_TABSTOP,
            16,
            363,
            396,
            100,
            ID_INST_LIST,
        )
    };
    for item in &view.instances {
        let state = if item.is_self {
            "当前运行中"
        } else if item.running {
            "运行中"
        } else {
            "未运行"
        };
        let line = format!("{}  [{}]", item.id, state);
        let w = to_wide(&line);
        unsafe {
            SendMessageW(
                inst_list,
                LB_ADDSTRING_MSG,
                None,
                Some(LPARAM(w.as_ptr() as isize)),
            );
        }
    }
    button(
        "新开一只猫",
        420,
        363,
        78,
        26,
        ID_INST_NEW,
        BS_PUSHBUTTON as u32,
    );
    button(
        "停止选中",
        420,
        397,
        78,
        26,
        ID_INST_STOP,
        BS_PUSHBUTTON as u32,
    );

    // 底部确认/取消
    button("保存", 332, 482, 76, 28, ID_SAVE, BS_DEFPUSHBUTTON as u32);
    button("取消", 418, 482, 76, 28, ID_CANCEL, BS_PUSHBUTTON as u32);
}

#[allow(clippy::too_many_arguments)]
unsafe fn add_control(
    parent: HWND,
    inst: HINSTANCE,
    font: HFONT,
    class: &str,
    text: &str,
    style: WINDOW_STYLE,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    id: i32,
) -> HWND {
    let wc = to_wide(class);
    let wt = to_wide(text);
    let ctrl = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            PCWSTR(wc.as_ptr()),
            PCWSTR(wt.as_ptr()),
            style,
            x,
            y,
            w,
            h,
            Some(parent),
            Some(HMENU(id as isize as *mut core::ffi::c_void)),
            Some(inst),
            None,
        )
    }
    .unwrap_or_default();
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

unsafe extern "system" fn dialog_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // 拦截任何意外 panic，绝不让 unwinding 穿过 Win32 extern "system" 边界。
    std::panic::catch_unwind(|| unsafe { dialog_proc_inner(hwnd, msg, wparam, lparam) })
        .unwrap_or_else(|_| unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) })
}

unsafe fn dialog_proc_inner(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_COMMAND => {
            let id = (wparam.0 & 0xFFFF) as i32;
            let notify = ((wparam.0 >> 16) & 0xFFFF) as u32;
            if notify != BN_CLICKED_CODE {
                return LRESULT(0);
            }
            match id {
                ID_REM_ADD => unsafe { handle_add_reminder(hwnd) },
                ID_REM_DEL => unsafe { handle_remove_reminder(hwnd) },
                ID_INST_NEW => {
                    let _ = ACTIVE.try_with(|slot| {
                        if let Ok(mut guard) = slot.try_borrow_mut()
                            && let Some(state) = guard.as_mut()
                        {
                            state.start_new_instance = true;
                        }
                    });
                }
                ID_INST_STOP => unsafe { handle_stop_instance(hwnd) },
                ID_SAVE => unsafe { handle_save(hwnd) },
                ID_CANCEL => {
                    let _ = ACTIVE.try_with(|slot| {
                        if let Ok(mut guard) = slot.try_borrow_mut()
                            && let Some(state) = guard.as_mut()
                        {
                            state.done = true;
                        }
                    });
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            let _ = ACTIVE.try_with(|slot| {
                if let Ok(mut guard) = slot.try_borrow_mut()
                    && let Some(state) = guard.as_mut()
                {
                    state.done = true;
                }
            });
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

unsafe fn read_text(hwnd: HWND, id: i32) -> String {
    let Ok(ctrl) = (unsafe { GetDlgItem(Some(hwnd), id) }) else {
        return String::new();
    };
    let len = unsafe { GetWindowTextLengthW(ctrl) };
    if len <= 0 {
        return String::new();
    }
    let mut buf = vec![0u16; (len + 1) as usize];
    let got = unsafe { GetWindowTextW(ctrl, &mut buf) };
    String::from_utf16_lossy(&buf[..got as usize])
        .trim()
        .to_string()
}

unsafe fn is_checked(hwnd: HWND, id: i32) -> bool {
    let Ok(ctrl) = (unsafe { GetDlgItem(Some(hwnd), id) }) else {
        return false;
    };
    unsafe { SendMessageW(ctrl, BM_GETCHECK_MSG, None, None).0 as usize == BST_CHECKED_VAL }
}

unsafe fn handle_add_reminder(hwnd: HWND) {
    let text = unsafe { read_text(hwnd, ID_REM_TEXT) };
    let every = unsafe { read_text(hwnd, ID_REM_EVERY) }
        .parse::<u64>()
        .unwrap_or(0);
    if text.is_empty() || !(5..=1440).contains(&every) {
        return;
    }
    let window = unsafe { read_text(hwnd, ID_REM_WINDOW) };
    let (from, to) = match window.split_once('-') {
        Some((a, b)) if !a.trim().is_empty() && !b.trim().is_empty() => {
            (Some(a.trim().to_string()), Some(b.trim().to_string()))
        }
        _ => (None, None),
    };
    let display = if let (Some(f), Some(t)) = (&from, &to) {
        format!("{text}  每 {every} 分钟  ({f}-{t})")
    } else {
        format!("{text}  每 {every} 分钟")
    };
    if let Ok(list) = unsafe { GetDlgItem(Some(hwnd), ID_REM_LIST) } {
        let w = to_wide(&display);
        unsafe {
            SendMessageW(
                list,
                LB_ADDSTRING_MSG,
                None,
                Some(LPARAM(w.as_ptr() as isize)),
            );
        }
    }
    if let Ok(ctrl) = unsafe { GetDlgItem(Some(hwnd), ID_REM_TEXT) } {
        let empty = to_wide("");
        unsafe {
            let _ = SetWindowTextW(ctrl, PCWSTR(empty.as_ptr()));
        }
    }
    ACTIVE.with(|slot| {
        if let Some(state) = slot.borrow_mut().as_mut() {
            state.reminders.push(ReminderSlot::Added(NewReminder {
                text,
                every_minutes: every,
                from,
                to,
            }));
        }
    });
}

unsafe fn handle_remove_reminder(hwnd: HWND) {
    let Ok(list) = (unsafe { GetDlgItem(Some(hwnd), ID_REM_LIST) }) else {
        return;
    };
    let sel = unsafe { SendMessageW(list, LB_GETCURSEL_MSG, None, None).0 };
    if sel < 0 {
        return;
    }
    let idx = sel as usize;
    unsafe {
        SendMessageW(list, LB_DELETESTRING_MSG, Some(WPARAM(idx)), None);
    }
    ACTIVE.with(|slot| {
        if let Some(state) = slot.borrow_mut().as_mut()
            && idx < state.reminders.len()
            && let ReminderSlot::Existing(existing_id) = state.reminders.remove(idx)
        {
            state.remove_reminder_ids.push(existing_id);
        }
    });
}

unsafe fn handle_stop_instance(hwnd: HWND) {
    let Ok(list) = (unsafe { GetDlgItem(Some(hwnd), ID_INST_LIST) }) else {
        return;
    };
    let sel = unsafe { SendMessageW(list, LB_GETCURSEL_MSG, None, None).0 };
    if sel < 0 {
        return;
    }
    let idx = sel as usize;
    let removed = ACTIVE
        .try_with(|slot| {
            if let Ok(mut guard) = slot.try_borrow_mut()
                && let Some(state) = guard.as_mut()
                && idx < state.instance_ids.len()
            {
                let id = state.instance_ids.remove(idx);
                if !state.stop_instance_ids.contains(&id) {
                    state.stop_instance_ids.push(id);
                }
                return true;
            }
            false
        })
        .unwrap_or(false);
    if removed {
        unsafe {
            SendMessageW(list, LB_DELETESTRING_MSG, Some(WPARAM(idx)), None);
        }
    }
}

unsafe fn handle_save(hwnd: HWND) {
    let llm_enabled = unsafe { is_checked(hwnd, ID_LLM_ENABLED) };
    let provider_idx = unsafe { GetDlgItem(Some(hwnd), ID_LLM_PROVIDER) }
        .map(|ctrl| unsafe { SendMessageW(ctrl, CB_GETCURSEL_MSG, None, None).0 })
        .unwrap_or(0);
    let llm_provider = if provider_idx == 1 {
        "deepseek".to_string()
    } else {
        "glm".to_string()
    };
    let llm_model = unsafe { read_text(hwnd, ID_LLM_MODEL) };
    let llm_base_url = unsafe { read_text(hwnd, ID_LLM_BASE_URL) };
    let key = unsafe { read_text(hwnd, ID_LLM_KEY) };
    let llm_api_key = (!key.is_empty()).then_some(key);
    let volume = unsafe { read_text(hwnd, ID_VOLUME) }
        .parse::<u16>()
        .unwrap_or(80)
        .min(100) as u8;
    let muted = unsafe { is_checked(hwnd, ID_MUTED) };
    let autostart = unsafe { is_checked(hwnd, ID_AUTOSTART) };

    ACTIVE.with(|slot| {
        if let Some(state) = slot.borrow_mut().as_mut() {
            let add_reminders = std::mem::take(&mut state.reminders)
                .into_iter()
                .filter_map(|item| match item {
                    ReminderSlot::Added(rem) => Some(rem),
                    ReminderSlot::Existing(_) => None,
                })
                .collect();
            state.saved = Some(SettingsPatch {
                llm_enabled,
                llm_provider,
                llm_model,
                llm_base_url,
                llm_api_key,
                volume,
                muted,
                autostart,
                add_reminders,
                remove_reminder_ids: std::mem::take(&mut state.remove_reminder_ids),
                start_new_instance: state.start_new_instance,
                stop_instance_ids: std::mem::take(&mut state.stop_instance_ids),
            });
            state.done = true;
        }
    });
}

unsafe fn create_ui_font() -> HFONT {
    let face = to_wide("Segoe UI");
    unsafe {
        CreateFontW(
            -14,
            0,
            0,
            0,
            FW_NORMAL.0 as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            FONT_OUTPUT_PRECISION(0),
            FONT_CLIP_PRECISION(0),
            FONT_QUALITY(0),
            0,
            PCWSTR(face.as_ptr()),
        )
    }
}

unsafe fn register_class(class: &[u16], inst: HINSTANCE) -> io::Result<()> {
    let wc = WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as u32,
        lpfnWndProc: Some(dialog_proc),
        hInstance: inst,
        hCursor: unsafe { LoadCursorW(None, IDC_ARROW) }.unwrap_or_default(),
        hbrBackground: HBRUSH((COLOR_BTNFACE.0 + 1) as isize as *mut core::ffi::c_void),
        lpszClassName: PCWSTR(class.as_ptr()),
        ..Default::default()
    };
    if unsafe { RegisterClassExW(&wc) } != 0 {
        return Ok(());
    }
    let err = unsafe { GetLastError() };
    if err == ERROR_CLASS_ALREADY_EXISTS {
        Ok(())
    } else {
        Err(to_io(windows::core::Error::from(err)))
    }
}
