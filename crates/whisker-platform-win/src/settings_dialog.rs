//! 原生 Win32 设置面板：macOS 15 Sequoia 侧边栏导航 + 单列分组卡片风格，不嵌 WebView、不开端口，支持 Per-Monitor DPI。
//! 子模块导航：控件布局与重排 `controls`、事件处理与重绘 `handlers`、控件 ID 与消息常量 `ids`、实例管理交互 `instances`、多模式定时提醒 `reminders`、保存与归一化 `save`、左侧导航边栏 `sidebar`、窗口生命周期与外观刷新 `window`。

use std::{
    cell::RefCell,
    io,
    sync::atomic::{AtomicIsize, AtomicU64, Ordering},
};

use whisker_core::{behavior::WanderFrequency, gaze::GazeMode};
use whisker_platform::settings::{
    InstanceView, NewReminder, ReminderView, SettingsPatch, SettingsView,
};
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::PCWSTR;

use crate::{
    to_io, to_wide,
    ui::{
        UiBrushes, UiFonts, center_in_work, cursor_dpi_and_work, init_common_controls,
        outer_size_for_client, scale_dpi, theme,
    },
};

mod controls;
mod handlers;
mod ids;
mod instances;
mod reminders;
mod save;
mod sidebar;
mod window;
use controls::{CLIENT_H, CLIENT_W, populate_controls};
use handlers::{is_checked, read_text};
use ids::*;
use save::handle_save;
pub(super) use save::{provider_index, resolve_provider, same_data_dir};
use window::{DialogGuard, register_class, register_right_pane_class};
pub(crate) use window::{apply_app_icon, is_settings_window, refresh_appearance};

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
    backdrop: theme::SidebarBackdrop,
    right_pane: HWND,
    active_page: usize,
    hovered_page: Option<usize>,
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

/// 在右侧内容容器（或回退至顶层对话框）中按控件 ID 查找子控件句柄。
pub(super) unsafe fn dlg_item(hwnd: HWND, id: i32) -> windows::core::Result<HWND> {
    let host = with_active(|s| s.right_pane)
        .filter(|h| !h.is_invalid())
        .unwrap_or(hwnd);
    unsafe { GetDlgItem(Some(host), id) }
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
    let pane_class = to_wide(RIGHT_PANE_CLASS);
    let title = to_wide("VooCat 设置");
    let (dpi, work) = cursor_dpi_and_work();
    let (width, height) = outer_size_for_client(CLIENT_W, CLIENT_H, WIN_STYLE, WIN_EX_STYLE, dpi);
    let (x, y) = center_in_work(width, height, work);

    // SAFETY: 窗口、字体与全局状态由 DialogGuard 统一负责成对销毁。
    unsafe {
        let instance = GetModuleHandleW(None).map_err(to_io)?;
        register_class(&class, HINSTANCE(instance.0))?;
        register_right_pane_class(&pane_class, HINSTANCE(instance.0))?;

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
                backdrop: theme::SidebarBackdrop::None,
                right_pane: HWND::default(),
                active_page: 0,
                hovered_page: None,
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
        let backdrop = theme::apply_sidebar_acrylic(hwnd, scale_dpi(sidebar::SIDEBAR_W, dpi));
        let pane_ex = if backdrop.is_win10_swca() {
            WS_EX_CONTROLPARENT | WS_EX_LAYERED
        } else {
            WS_EX_CONTROLPARENT
        };
        let sw = scale_dpi(sidebar::SIDEBAR_W, dpi);
        let cw = scale_dpi(CLIENT_W, dpi);
        let ch = scale_dpi(CLIENT_H, dpi);
        let right_pane = CreateWindowExW(
            pane_ex,
            PCWSTR(pane_class.as_ptr()),
            PCWSTR::null(),
            WS_CHILD | WS_VISIBLE | WS_CLIPCHILDREN,
            sw,
            0,
            cw - sw,
            ch,
            Some(hwnd),
            None,
            Some(HINSTANCE(instance.0)),
            None,
        )
        .map_err(to_io)?;
        if backdrop.is_win10_swca() {
            let _ = SetLayeredWindowAttributes(right_pane, COLORREF(0), 255, LWA_ALPHA);
        }
        with_active(|s| {
            s.backdrop = backdrop;
            s.right_pane = right_pane;
        });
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
            populate_controls(hwnd, right_pane, HINSTANCE(instance.0), dpi, handles, view);
        }
        theme::apply_tree_control_themes(hwnd);
        let _ = ShowWindow(hwnd, SW_SHOWNORMAL);
        let _ = SetForegroundWindow(hwnd);
        // 窗口可见并成为前台后再补刷一次材质与边框，确保首帧即呈毛玻璃而无需点击/拖拽触发。
        let backdrop = theme::apply_sidebar_acrylic(hwnd, scale_dpi(sidebar::SIDEBAR_W, dpi));
        with_active(|s| s.backdrop = backdrop);
        let _ = SetWindowPos(
            hwnd,
            None,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );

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
