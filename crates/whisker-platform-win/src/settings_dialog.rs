//! 原生 Win32 设置面板：macOS 15 分组卡片风格，不嵌 WebView、不开端口，支持 Per-Monitor DPI。
//! 子模块导航：控件布局与重排 `controls`、事件处理与重绘 `handlers`、实例管理交互 `instances`、多模式定时提醒 `reminders`、保存与归一化 `save`。

use std::{
    cell::RefCell,
    io,
    sync::atomic::{AtomicIsize, AtomicU64, Ordering},
};

use whisker_core::{behavior::WanderFrequency, gaze::GazeMode};
use whisker_platform::settings::{
    InstanceView, NewReminder, ReminderView, SettingsPatch, SettingsView,
};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::HBRUSH;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::PCWSTR;

use crate::{
    to_io, to_wide,
    ui::{
        UiBrushes, UiFonts, apply_fonts_to_tree, apply_window_chrome, center_in_work,
        cursor_dpi_and_work, init_common_controls, outer_size_for_client, theme,
    },
};

mod controls;
mod handlers;
mod instances;
mod reminders;
mod save;
use controls::{CLIENT_H, CLIENT_W, populate_controls};
use handlers::{dialog_proc, is_checked, read_text};
use save::handle_save;
pub(super) use save::{provider_index, resolve_provider, same_data_dir};

const DIALOG_CLASS: &str = "VooCatSettingsDialog";
const WIN_STYLE: WINDOW_STYLE =
    WINDOW_STYLE(WS_OVERLAPPED.0 | WS_CAPTION.0 | WS_SYSMENU.0 | WS_CLIPCHILDREN.0);
const WIN_EX_STYLE: WINDOW_EX_STYLE = WINDOW_EX_STYLE(WS_EX_TOPMOST.0);

const BM_GETCHECK_MSG: u32 = 0x00F0;
const LB_ADDSTRING_MSG: u32 = 0x0180;
const LB_INSERTSTRING_MSG: u32 = 0x0181;
const LB_DELETESTRING_MSG: u32 = 0x0182;
const LB_SETCURSEL_MSG: u32 = 0x0186;
const LB_GETCURSEL_MSG: u32 = 0x0188;
const BST_CHECKED_VAL: usize = 1;
const WM_MODELS_DONE: u32 = WM_APP + 10;
const WM_MODS_DONE: u32 = WM_APP + 11;

const ID_LLM_ENABLED: i32 = 101;
const ID_LLM_PROVIDER: i32 = 102;
const ID_LLM_MODEL: i32 = 103;
const ID_LLM_BASE_URL: i32 = 104;
const ID_LLM_KEY: i32 = 105;
const ID_LLM_MODEL_PICK: i32 = 106;
const ID_LLM_MODEL_FETCH: i32 = 107;
const ID_LLM_MODEL_HINT: i32 = 108;
const ID_VOLUME: i32 = 201;
const ID_MUTED: i32 = 202;
const ID_AUTOSTART: i32 = 203;
const ID_WANDER: i32 = 204;
const ID_DND: i32 = 205;
const ID_CAT_NAME: i32 = 206;
const ID_DATA_DIR: i32 = 207;
const ID_DATA_DIR_OPEN: i32 = 208;
const ID_DATA_DIR_CHANGE: i32 = 209;
const ID_DATA_DIR_HINT: i32 = 210;
const ID_SHADOW_STYLE: i32 = 211;
const ID_REM_LIST: i32 = 301;
const ID_REM_TEXT: i32 = 302;
const ID_REM_EVERY: i32 = 303;
const ID_REM_WINDOW: i32 = 304;
const ID_REM_ADD: i32 = 305;
const ID_REM_DEL: i32 = 306;
const ID_REM_MODE: i32 = 307;
const ID_REM_AT: i32 = 308;
const ID_REM_HINT: i32 = 309;
const ID_REM_TOGGLE: i32 = 310;
const ID_REM_PRUNE: i32 = 311;
const ID_REM_DAYS: i32 = 312;
const ID_INST_LIST: i32 = 401;
const ID_INST_NEW: i32 = 402;
const ID_INST_STOP: i32 = 403;
const ID_INST_DEL: i32 = 404;
const ID_INST_RENAME: i32 = 405;
/// 使用 Win32 标准 IDOK / IDCANCEL，配合 `DM_GETDEFID` 与 `IsDialogMessageW` 支持回车保存与 Esc 取消。
const ID_SAVE: i32 = 1;
const ID_CANCEL: i32 = 2;

const ID_SEC_LLM: i32 = 500;
const ID_SEC_GENERAL: i32 = 501;
const ID_SEC_REM: i32 = 502;
const ID_SEC_INST: i32 = 503;
const ID_SEC_MODS: i32 = 504;
const ID_SEC_TOKEN: i32 = 505;
const ID_MOD_LIST: i32 = 601;
const ID_MOD_HINT: i32 = 602;
const ID_MOD_TOGGLE: i32 = 603;
const ID_MOD_RELOAD: i32 = 604;
const ID_MOD_IMPORT: i32 = 605;
const ID_MOD_UNINSTALL: i32 = 606;
const ID_TOKEN_NOTE: i32 = 701;
const ID_TOKEN_REFRESH: i32 = 702;
const ID_TOKEN_TEXT: i32 = 703;
const ID_UNIT_EVERY: i32 = 510;
const ID_UNIT_MIN: i32 = 511;
const ID_LBL_PROVIDER: i32 = 520;
const ID_LBL_MODEL: i32 = 521;
const ID_LBL_BASE_URL: i32 = 522;
const ID_LBL_KEY: i32 = 523;
const ID_LBL_VOLUME: i32 = 524;
const ID_LBL_WANDER: i32 = 525;
const ID_LBL_DATA_DIR: i32 = 526;
const ID_LBL_CAT_NAME: i32 = 527;
const ID_LBL_SHADOW_STYLE: i32 = 528;

static SETTINGS_HWND: AtomicIsize = AtomicIsize::new(0);
static NEXT_SESSION_ID: AtomicU64 = AtomicU64::new(1);

enum ReminderSlot {
    Existing(ReminderView),
    Added(NewReminder),
}

struct DialogState {
    session_id: u64,
    dpi: i32,
    fonts: UiFonts,
    brushes: UiBrushes,
    focused_id: i32,
    done: bool,
    saved: Option<SettingsPatch>,
    gaze_mode: GazeMode,
    initial_llm_provider: String,
    provider_sel: usize,
    model_fetch_seq: u64,
    model_fetching: bool,
    models: Vec<String>,
    current_data_dir: String,
    initial_pending_data_dir: Option<String>,
    pending_data_dir: Option<String>,
    data_dir_overridden: bool,
    data_dir_writable: bool,
    rem_mode: usize,
    rem_hint_is_error: bool,
    reminders: Vec<ReminderSlot>,
    remove_reminder_ids: Vec<String>,
    set_reminder_enabled: Vec<(String, bool)>,
    prune_done_reminders: bool,
    instances: Vec<InstanceView>,
    instance_names: std::collections::HashMap<String, String>,
    start_new_instance: bool,
    stop_instance_ids: Vec<String>,
    mods: Vec<whisker_platform::settings::ModEntryView>,
    mod_seq: u64,
    mod_busy: bool,
    pending_import_zip: Option<String>,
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

/// 为顶层窗口加载并绑定内嵌资源图标（ID `1`）；宿主无图标资源时安静保留系统默认图标。
pub(crate) unsafe fn apply_app_icon(hwnd: HWND, inst: HINSTANCE) {
    const ICON_RES: PCWSTR = PCWSTR(core::ptr::without_provenance(1));
    let load_and_set =
        |kind: u32, cx_metric: SYSTEM_METRICS_INDEX, cy_metric: SYSTEM_METRICS_INDEX| {
            // SAFETY: `inst` 为当前进程模块句柄，`LR_SHARED` 由系统缓存并管理生命周期，不得手动 DestroyIcon。
            unsafe {
                let cx = GetSystemMetrics(cx_metric);
                let cy = GetSystemMetrics(cy_metric);
                let (w, h, flags) = if cx > 0 && cy > 0 {
                    (cx, cy, LR_SHARED)
                } else {
                    (0, 0, LR_DEFAULTSIZE | LR_SHARED)
                };
                if let Ok(handle) = LoadImageW(Some(inst), ICON_RES, IMAGE_ICON, w, h, flags)
                    && !handle.is_invalid()
                {
                    let _ = SendMessageW(
                        hwnd,
                        WM_SETICON,
                        Some(WPARAM(kind as usize)),
                        Some(LPARAM(handle.0 as isize)),
                    );
                }
            }
        };
    load_and_set(ICON_SMALL, SM_CXSMICON, SM_CYSMICON);
    load_and_set(ICON_BIG, SM_CXICON, SM_CYICON);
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
        SETTINGS_HWND.store(0, Ordering::Release);
        handlers::clear_model_results();
        handlers::clear_mod_results();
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
    handlers::clear_model_results();
    handlers::clear_mod_results();
    let session_id = NEXT_SESSION_ID.fetch_add(1, Ordering::Relaxed);
    let class = to_wide(DIALOG_CLASS);
    let title = to_wide("VooCat 设置");
    let (dpi, work) = cursor_dpi_and_work();
    let (width, height) = outer_size_for_client(CLIENT_W, CLIENT_H, WIN_STYLE, WIN_EX_STYLE, dpi);
    let (x, y) = center_in_work(width, height, work);

    // SAFETY: 窗口、字体与全局状态由 DialogGuard 统一负责成对销毁。
    unsafe {
        let instance = GetModuleHandleW(None).map_err(to_io)?;
        register_class(&class, HINSTANCE(instance.0))?;

        let instance_names: std::collections::HashMap<String, String> = view
            .instances
            .iter()
            .filter_map(|it| {
                whisker_platform::settings::instance_cat_name(&it.id)
                    .filter(|n| !n.trim().is_empty())
                    .map(|n| (it.id.clone(), n))
            })
            .collect();
        let prov_sel = provider_index(&view.llm_provider);
        ACTIVE.with(|slot| {
            *slot.borrow_mut() = Some(DialogState {
                session_id,
                dpi,
                fonts: UiFonts::new(dpi),
                brushes: UiBrushes::new(),
                focused_id: 0,
                done: false,
                saved: None,
                gaze_mode: view.gaze_mode,
                initial_llm_provider: view.llm_provider.clone(),
                provider_sel: prov_sel,
                model_fetch_seq: 0,
                model_fetching: false,
                models: Vec::new(),
                current_data_dir: view.data_dir.clone(),
                initial_pending_data_dir: view.pending_data_dir.clone(),
                pending_data_dir: None,
                data_dir_overridden: view.data_dir_overridden,
                data_dir_writable: view.data_dir_writable,
                rem_mode: 0,
                rem_hint_is_error: false,
                reminders: view
                    .reminders
                    .iter()
                    .cloned()
                    .map(ReminderSlot::Existing)
                    .collect(),
                remove_reminder_ids: Vec::new(),
                set_reminder_enabled: Vec::new(),
                prune_done_reminders: false,
                instances: view.instances.clone(),
                instance_names,
                start_new_instance: false,
                stop_instance_ids: Vec::new(),
                mods: whisker_platform::settings::initial_mods(),
                mod_seq: 0,
                mod_busy: false,
                pending_import_zip: None,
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
        SETTINGS_HWND.store(hwnd.0 as isize, Ordering::Release);
        apply_window_chrome(hwnd);
        apply_app_icon(hwnd, HINSTANCE(instance.0));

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
