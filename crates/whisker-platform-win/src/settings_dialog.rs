//! 原生 Win32 设置面板：macOS 15 分组卡片风格，不嵌 WebView、不开端口，支持 Per-Monitor DPI。
//! 子模块导航：控件布局与重排 `controls`、事件处理与重绘 `handlers`。

use std::{
    cell::RefCell,
    io,
    sync::atomic::{AtomicIsize, Ordering},
};

use whisker_core::{behavior::WanderFrequency, gaze::GazeMode};
use whisker_platform::settings::{NewReminder, SettingsPatch, SettingsView};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::HBRUSH;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::PCWSTR;

use crate::{
    to_io, to_wide,
    ui::{
        UiBrushes, UiFonts, apply_fonts_to_tree, apply_window_chrome, center_in_work,
        cursor_dpi_and_work, init_common_controls, outer_size_for_client, segmented, theme,
    },
};

mod controls;
mod handlers;
use controls::{CLIENT_H, CLIENT_W, populate_controls};
use handlers::{dialog_proc, is_checked, read_text};

const DIALOG_CLASS: &str = "VooCatSettingsDialog";
const WIN_STYLE: WINDOW_STYLE =
    WINDOW_STYLE(WS_OVERLAPPED.0 | WS_CAPTION.0 | WS_SYSMENU.0 | WS_CLIPCHILDREN.0);
const WIN_EX_STYLE: WINDOW_EX_STYLE = WINDOW_EX_STYLE(WS_EX_TOPMOST.0);

const BM_GETCHECK_MSG: u32 = 0x00F0;
const LB_ADDSTRING_MSG: u32 = 0x0180;
const LB_DELETESTRING_MSG: u32 = 0x0182;
const LB_GETCURSEL_MSG: u32 = 0x0188;
const BST_CHECKED_VAL: usize = 1;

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
const ID_DATA_DIR: i32 = 207;
const ID_DATA_DIR_OPEN: i32 = 208;
const ID_DATA_DIR_CHANGE: i32 = 209;
const ID_DATA_DIR_HINT: i32 = 210;
const ID_REM_LIST: i32 = 301;
const ID_REM_TEXT: i32 = 302;
const ID_REM_EVERY: i32 = 303;
const ID_REM_WINDOW: i32 = 304;
const ID_REM_ADD: i32 = 305;
const ID_REM_DEL: i32 = 306;
const ID_INST_LIST: i32 = 401;
const ID_INST_NEW: i32 = 402;
const ID_INST_STOP: i32 = 403;
/// 使用 Win32 标准 IDOK / IDCANCEL，配合 `DM_GETDEFID` 与 `IsDialogMessageW` 支持回车保存与 Esc 取消。
const ID_SAVE: i32 = 1;
const ID_CANCEL: i32 = 2;

const ID_SEC_LLM: i32 = 500;
const ID_SEC_GENERAL: i32 = 501;
const ID_SEC_REM: i32 = 502;
const ID_SEC_INST: i32 = 503;
const ID_UNIT_EVERY: i32 = 510;
const ID_UNIT_MIN: i32 = 511;
const ID_LBL_PROVIDER: i32 = 520;
const ID_LBL_MODEL: i32 = 521;
const ID_LBL_BASE_URL: i32 = 522;
const ID_LBL_KEY: i32 = 523;
const ID_LBL_VOLUME: i32 = 524;
const ID_LBL_WANDER: i32 = 525;
const ID_LBL_DATA_DIR: i32 = 526;

const DATA_DIR_SAVED_HINT: &str = "新目录已保存，下次重启后生效；如要保留旧数据请退出后手动复制";

static SETTINGS_HWND: AtomicIsize = AtomicIsize::new(0);

enum ReminderSlot {
    Existing(String),
    Added(NewReminder),
}

struct DialogState {
    dpi: i32,
    fonts: UiFonts,
    brushes: UiBrushes,
    focused_id: i32,
    done: bool,
    saved: Option<SettingsPatch>,
    gaze_mode: GazeMode,
    current_data_dir: String,
    initial_pending_data_dir: Option<String>,
    pending_data_dir: Option<String>,
    data_dir_overridden: bool,
    data_dir_writable: bool,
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

/// 判断给定窗口是否属于当前打开的设置面板，用于前景应用监控过滤。
pub(crate) fn is_settings_window(hwnd: HWND) -> bool {
    let raw = SETTINGS_HWND.load(Ordering::Relaxed);
    if raw == 0 || hwnd.is_invalid() {
        return false;
    }
    if hwnd.0 as isize == raw {
        return true;
    }
    // SAFETY: GetAncestor 仅读取窗口所有者链。
    unsafe { GetAncestor(hwnd, GA_ROOTOWNER) }.0 as isize == raw
}

/// 系统主题或 UI 字体切换时热更新当前打开的设置面板。
pub(crate) fn refresh_appearance(font_changed: bool) {
    let raw = SETTINGS_HWND.load(Ordering::Relaxed);
    if raw == 0 {
        return;
    }
    let hwnd = HWND(raw as *mut core::ffi::c_void);
    let Some((dpi, swap)) = with_active(|s| {
        s.brushes = UiBrushes::new();
        let swap = font_changed.then(|| {
            let old_h = s.fonts.handles();
            let next = UiFonts::new(s.dpi);
            let new_h = next.handles();
            (std::mem::replace(&mut s.fonts, next), old_h, new_h)
        });
        (s.dpi, swap)
    }) else {
        return;
    };
    // SAFETY: 借用已释放，句柄为当前 UI 线程设置面板。
    unsafe {
        if let Some((old_fonts, old_h, new_h)) = swap {
            apply_fonts_to_tree(hwnd, old_h, new_h, dpi);
            drop(old_fonts);
        }
        theme::apply_tree_control_themes(hwnd);
        theme::redraw_window_tree(hwnd);
    }
}

/// 保证无论正常关闭还是中途出错，窗口先销毁再释放字体/画刷与 ACTIVE 状态，永不锁死设置入口。
struct DialogGuard {
    hwnd: HWND,
}

impl Drop for DialogGuard {
    fn drop(&mut self) {
        SETTINGS_HWND.store(0, Ordering::Relaxed);
        if !self.hwnd.is_invalid() {
            // SAFETY: 句柄由本线程创建并独占持有。
            unsafe {
                let _ = DestroyWindow(self.hwnd);
            }
        }
        let _ = ACTIVE.try_with(|slot| {
            let _ = slot.try_borrow_mut().map(|mut g| g.take());
        });
    }
}

/// 打开模态设置面板。用户点保存返回变更集，取消或关闭返回 None。
pub fn show(view: &SettingsView) -> io::Result<Option<SettingsPatch>> {
    if ACTIVE.with(|slot| slot.borrow().is_some()) {
        return Ok(None);
    }
    init_common_controls();
    let class = to_wide(DIALOG_CLASS);
    let title = to_wide("VooCat 设置");
    let (dpi, work) = cursor_dpi_and_work();
    let (width, height) = outer_size_for_client(CLIENT_W, CLIENT_H, WIN_STYLE, WIN_EX_STYLE, dpi);
    let (x, y) = center_in_work(width, height, work);

    // SAFETY: 窗口、字体与全局状态由 DialogGuard 统一负责成对销毁。
    unsafe {
        let instance = GetModuleHandleW(None).map_err(to_io)?;
        register_class(&class, HINSTANCE(instance.0))?;

        ACTIVE.with(|slot| {
            *slot.borrow_mut() = Some(DialogState {
                dpi,
                fonts: UiFonts::new(dpi),
                brushes: UiBrushes::new(),
                focused_id: 0,
                done: false,
                saved: None,
                gaze_mode: view.gaze_mode,
                current_data_dir: view.data_dir.clone(),
                initial_pending_data_dir: view.pending_data_dir.clone(),
                pending_data_dir: None,
                data_dir_overridden: view.data_dir_overridden,
                data_dir_writable: view.data_dir_writable,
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
        };

        let hwnd = CreateWindowExW(
            WIN_EX_STYLE,
            PCWSTR(class.as_ptr()),
            PCWSTR(title.as_ptr()),
            WIN_STYLE,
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
        SETTINGS_HWND.store(hwnd.0 as isize, Ordering::Relaxed);
        apply_window_chrome(hwnd);

        let fonts_copy = ACTIVE.with(|slot| {
            slot.borrow().as_ref().map(|s| controls::FontHandles {
                body: s.fonts.body,
                semibold: s.fonts.semibold,
                section: s.fonts.section,
                caption: s.fonts.caption,
            })
        });
        if let Some(handles) = fonts_copy {
            populate_controls(hwnd, HINSTANCE(instance.0), dpi, handles, view);
        }
        theme::apply_tree_control_themes(hwnd);
        let _ = ShowWindow(hwnd, SW_SHOWNORMAL);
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
        let saved = ACTIVE.with(|slot| slot.borrow_mut().as_mut().and_then(|s| s.saved.take()));
        drop(guard);
        Ok(saved)
    }
}

unsafe fn handle_save(hwnd: HWND) {
    let llm_enabled = unsafe { is_checked(hwnd, ID_LLM_ENABLED) };
    let provider_idx = unsafe { GetDlgItem(Some(hwnd), ID_LLM_PROVIDER) }
        .map(|ctrl| unsafe { segmented::get_sel(ctrl) })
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
    let wander_idx = unsafe { GetDlgItem(Some(hwnd), ID_WANDER) }
        .map(|ctrl| unsafe { segmented::get_sel(ctrl) })
        .unwrap_or(1);
    let wander = match wander_idx {
        0 => WanderFrequency::Off,
        2 => WanderFrequency::Normal,
        _ => WanderFrequency::Rare,
    };

    let notify_data_dir = with_active(|state| {
        let baseline = state
            .initial_pending_data_dir
            .as_deref()
            .unwrap_or(&state.current_data_dir);
        let data_dir = if !state.data_dir_overridden && state.data_dir_writable {
            state
                .pending_data_dir
                .take()
                .filter(|p| !p.trim().is_empty() && !same_data_dir(p, baseline))
        } else {
            None
        };
        let changed = data_dir.is_some();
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
            gaze_mode: state.gaze_mode,
            data_dir,
            add_reminders,
            remove_reminder_ids: std::mem::take(&mut state.remove_reminder_ids),
            start_new_instance: state.start_new_instance,
            stop_instance_ids: std::mem::take(&mut state.stop_instance_ids),
        });
        state.done = true;
        changed
    })
    .unwrap_or(false);

    if notify_data_dir {
        let msg = to_wide(DATA_DIR_SAVED_HINT);
        let title = to_wide("VooCat 设置");
        // SAFETY: ACTIVE 借用已释放，MessageBoxW 仅在本 UI 线程模态弹出提示。
        unsafe {
            let _ = MessageBoxW(
                Some(hwnd),
                PCWSTR(msg.as_ptr()),
                PCWSTR(title.as_ptr()),
                MB_OK | MB_ICONINFORMATION,
            );
        }
    }
}

pub(super) fn same_data_dir(a: &str, b: &str) -> bool {
    a.trim().eq_ignore_ascii_case(b.trim())
}

unsafe fn register_class(class: &[u16], inst: HINSTANCE) -> io::Result<()> {
    unsafe {
        crate::register_window_class(
            PCWSTR(class.as_ptr()),
            inst,
            WNDCLASS_STYLES(0),
            Some(dialog_proc),
            HBRUSH::default(),
        )
    }
}
