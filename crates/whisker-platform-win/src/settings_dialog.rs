//! 原生 Win32 设置面板：不嵌 WebView、不开端口，管理大模型、音量、开机自启、定时提醒与多实例。

use std::{cell::RefCell, io};

use whisker_core::{behavior::WanderFrequency, gaze::GazeMode};
use whisker_platform::settings::{NewReminder, SettingsPatch, SettingsView};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    COLOR_BTNFACE, DeleteObject, FONT_CLIP_PRECISION, FONT_OUTPUT_PRECISION, FONT_QUALITY,
    FW_NORMAL, HBRUSH, HFONT, HGDIOBJ,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::PCWSTR;

use crate::{to_io, to_wide};

mod handlers;
use handlers::{add_control, dialog_proc, is_checked, read_text};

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
const ID_WANDER: i32 = 204;
const ID_DND: i32 = 205;
const ID_GAZE_ACTION: i32 = 206;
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

fn with_active<R>(f: impl FnOnce(&mut DialogState) -> R) -> Option<R> {
    ACTIVE
        .try_with(|slot| {
            slot.try_borrow_mut()
                .ok()
                .and_then(|mut g| g.as_mut().map(f))
        })
        .ok()
        .flatten()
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
        let height = 592;
        let x = work.left.saturating_add(
            work.right
                .saturating_sub(work.left)
                .saturating_sub(width)
                .max(0)
                / 2,
        );
        let y = work.top.saturating_add(
            work.bottom
                .saturating_sub(work.top)
                .saturating_sub(height)
                .max(0)
                / 2,
        );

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

    label("自主散步", 16, 169, 64, 20);
    let wander_combo = unsafe {
        add_control(
            hwnd,
            inst,
            font,
            "COMBOBOX",
            "",
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE(CBS_DROPDOWNLIST as u32),
            84,
            165,
            140,
            120,
            ID_WANDER,
        )
    };
    for mode in [
        WanderFrequency::Off,
        WanderFrequency::Rare,
        WanderFrequency::Normal,
    ] {
        let w = to_wide(mode.label());
        unsafe {
            SendMessageW(
                wander_combo,
                CB_ADDSTRING_MSG,
                None,
                Some(LPARAM(w.as_ptr() as isize)),
            );
        }
    }
    let wander_idx = match view.wander {
        WanderFrequency::Off => 0,
        WanderFrequency::Rare => 1,
        WanderFrequency::Normal => 2,
    };
    unsafe {
        SendMessageW(
            wander_combo,
            CB_SETCURSEL_MSG,
            Some(WPARAM(wander_idx)),
            None,
        );
    }
    let chk_dnd = button("免打扰", 240, 168, 76, 22, ID_DND, BS_AUTOCHECKBOX as u32);
    if view.do_not_disturb {
        unsafe {
            SendMessageW(
                chk_dnd,
                BM_SETCHECK_MSG,
                Some(WPARAM(BST_CHECKED_VAL)),
                None,
            );
        }
    }
    let chk_gaze = button(
        "眼神配合动作(调试)",
        324,
        168,
        168,
        22,
        ID_GAZE_ACTION,
        BS_AUTOCHECKBOX as u32,
    );
    if view.gaze_mode == GazeMode::Action {
        unsafe {
            SendMessageW(
                chk_gaze,
                BM_SETCHECK_MSG,
                Some(WPARAM(BST_CHECKED_VAL)),
                None,
            );
        }
    }

    // 3. 定时提醒
    label("定时提醒", 16, 204, 120, 20);
    let rem_list = unsafe {
        add_control(
            hwnd,
            inst,
            font,
            "LISTBOX",
            "",
            WS_CHILD | WS_VISIBLE | WS_BORDER | WS_VSCROLL | WS_TABSTOP,
            16,
            227,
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
        227,
        72,
        26,
        ID_REM_DEL,
        BS_PUSHBUTTON as u32,
    );
    label("新提醒", 16, 336, 48, 20);
    edit("", 66, 333, 175, 22, ID_REM_TEXT, ES_AUTOHSCROLL as u32);
    label("分钟", 246, 336, 34, 20);
    edit("45", 282, 333, 44, 22, ID_REM_EVERY, ES_NUMBER as u32);
    edit("", 332, 333, 80, 22, ID_REM_WINDOW, ES_AUTOHSCROLL as u32);
    button("添加", 420, 332, 72, 24, ID_REM_ADD, BS_PUSHBUTTON as u32);

    // 4. 实例管理
    label("实例管理", 16, 372, 120, 20);
    let inst_list = unsafe {
        add_control(
            hwnd,
            inst,
            font,
            "LISTBOX",
            "",
            WS_CHILD | WS_VISIBLE | WS_BORDER | WS_VSCROLL | WS_TABSTOP,
            16,
            395,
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
        395,
        78,
        26,
        ID_INST_NEW,
        BS_PUSHBUTTON as u32,
    );
    button(
        "停止选中",
        420,
        429,
        78,
        26,
        ID_INST_STOP,
        BS_PUSHBUTTON as u32,
    );

    // 底部确认/取消
    button("保存", 332, 514, 76, 28, ID_SAVE, BS_DEFPUSHBUTTON as u32);
    button("取消", 418, 514, 76, 28, ID_CANCEL, BS_PUSHBUTTON as u32);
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
    let do_not_disturb = unsafe { is_checked(hwnd, ID_DND) };
    let gaze_mode = if unsafe { is_checked(hwnd, ID_GAZE_ACTION) } {
        GazeMode::Action
    } else {
        GazeMode::Cursor
    };
    let wander_idx = unsafe { GetDlgItem(Some(hwnd), ID_WANDER) }
        .map(|ctrl| unsafe { SendMessageW(ctrl, CB_GETCURSEL_MSG, None, None).0 })
        .unwrap_or(1);
    let wander = match wander_idx {
        0 => WanderFrequency::Off,
        2 => WanderFrequency::Normal,
        _ => WanderFrequency::Rare,
    };

    with_active(|state| {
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
            wander,
            do_not_disturb,
            gaze_mode,
            add_reminders,
            remove_reminder_ids: std::mem::take(&mut state.remove_reminder_ids),
            start_new_instance: state.start_new_instance,
            stop_instance_ids: std::mem::take(&mut state.stop_instance_ids),
        });
        state.done = true;
    });
}

unsafe fn create_ui_font() -> HFONT {
    unsafe {
        crate::create_font(
            "Segoe UI",
            -14,
            FW_NORMAL.0 as i32,
            FONT_OUTPUT_PRECISION(0),
            FONT_CLIP_PRECISION(0),
            FONT_QUALITY(0),
            0,
        )
    }
}

unsafe fn register_class(class: &[u16], inst: HINSTANCE) -> io::Result<()> {
    unsafe {
        crate::register_window_class(
            PCWSTR(class.as_ptr()),
            inst,
            WNDCLASS_STYLES(0),
            Some(dialog_proc),
            HBRUSH((COLOR_BTNFACE.0 + 1) as isize as *mut core::ffi::c_void),
        )
    }
}
