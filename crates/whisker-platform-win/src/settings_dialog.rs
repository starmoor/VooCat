//! 原生 Win32 设置面板：macOS 15 Sequoia 侧边栏导航 + 单列分组卡片风格，不嵌 WebView、不开端口，支持 Per-Monitor DPI。
//! 子模块导航：控件布局与重排 `controls`、专注与提醒纯逻辑 `focus_rem`、事件处理与重绘 `handlers`、控件 ID 与消息常量 `ids`、实例管理交互 `instances`、多模式定时提醒 `reminders`、保存与归一化 `save`、左侧导航边栏 `sidebar`、窗口生命周期与外观刷新 `window`。

use std::{
    cell::RefCell,
    io,
    sync::atomic::{AtomicIsize, AtomicU64, Ordering},
};

use whisker_core::{behavior::WanderFrequency, gaze::GazeMode};
use whisker_platform::settings::{
    InstanceView, NewReminder, ReminderView, SettingsPatch, SettingsView,
};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::PCWSTR;

use crate::{
    to_io, to_wide,
    ui::{
        UiBrushes, UiFonts, center_in_work, cursor_dpi_and_work, init_common_controls,
        outer_size_for_client, scale_dpi,
        scroll_pane::{OffscreenBgCache, ScrollState, create_scroll_pane, invalidate_content_rect},
        theme,
    },
};

mod controls;
mod focus_rem;
mod handlers;
mod ids;
mod instances;
mod reminders;
mod save;
mod sidebar;
mod window;
use controls::{CLIENT_H, CLIENT_W, HEADER_H, MIN_CLIENT_H, populate_controls, sync_host_layout};
use handlers::{is_checked, read_text};
use ids::*;
use save::handle_save;
pub(super) use save::{provider_index, resolve_provider, same_data_dir};
use window::{DialogGuard, register_class};
pub(crate) use window::{apply_app_icon, is_settings_window, refresh_appearance};

static SETTINGS_HWND: AtomicIsize = AtomicIsize::new(0);
static NEXT_SESSION_ID: AtomicU64 = AtomicU64::new(1);

enum ReminderSlot {
    Existing(ReminderView),
    Added(NewReminder),
}

struct DialogState {
    hwnd: HWND,
    scroll_pane: HWND,
    scroll: ScrollState,
    pane_cache: Option<OffscreenBgCache>,
    outer_w: i32,
    min_outer_h: i32,
    max_outer_h: i32,
    initial_ui_theme: whisker_render::ui::UiThemeSpec,
    initial_font_prefs: crate::ui::fonts::FontPrefs,
    session_id: u64,
    dpi: i32,
    fonts: UiFonts,
    brushes: UiBrushes,
    acrylic_enabled: bool,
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
    pomo_preset: usize,
    hovered_pomo_pill: Option<usize>,
    hovered_weekday_pill: Option<usize>,
    bedtime_hint_is_error: bool,
    rem_mode: usize,
    rem_weekdays: Vec<bool>,
    rem_card_state: crate::ui::card_list::CardListState,
    editing_rem_idx: Option<usize>,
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
    update_seq: u64,
    update_busy: bool,
    update_release: Option<whisker_platform::settings::UpdateReleaseInfo>,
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

/// 查找设置窗口中的子控件（优先查主窗口固定控件，再查滚动视口内分页控件）。
pub(super) unsafe fn get_ctrl(hwnd: HWND, id: i32) -> Option<HWND> {
    if let Ok(ctrl) = unsafe { GetDlgItem(Some(hwnd), id) } {
        return Some(ctrl);
    }
    let pane = with_active(|s| s.scroll_pane).unwrap_or_default();
    if !pane.is_invalid()
        && let Ok(ctrl) = unsafe { GetDlgItem(Some(pane), id) }
    {
        return Some(ctrl);
    }
    None
}

/// 按原窗口逻辑坐标局部失效滚动视口内区域（自动扣减侧边栏/顶栏与当前滚动偏移）。
pub(super) unsafe fn invalidate_page_rect(dpi: i32, x: i32, y: i32, w: i32, h: i32) {
    let Some((pane, scroll_pos)) = with_active(|s| (s.scroll_pane, s.scroll.scroll_pos)) else {
        return;
    };
    unsafe {
        invalidate_content_rect(
            pane,
            scroll_pos,
            dpi,
            x - sidebar::SIDEBAR_W,
            y - HEADER_H,
            w,
            h,
            2,
        );
    }
}

pub(super) fn outer_bounds(
    dpi: i32,
    work: windows::Win32::Foundation::RECT,
) -> (i32, i32, i32, i32) {
    let size = |h| outer_size_for_client(CLIENT_W, h, WIN_STYLE, WIN_EX_STYLE, dpi);
    let ((rw, rh), (_, mh)) = (size(CLIENT_H), size(MIN_CLIENT_H));
    let (ww, wh) = (
        (work.right - work.left).max(320),
        (work.bottom - work.top).max(240),
    );
    let min_h = mh.min(wh);
    let max_h = wh.max(min_h);
    (rw.min(ww), rh.min(max_h), min_h, max_h)
}

fn finish_and_destroy() -> Option<SettingsPatch> {
    let info = ACTIVE
        .try_with(|slot| {
            let mut g = slot.try_borrow_mut().ok()?;
            let mut state = g.take()?;
            let saved = state.saved.take();
            let hwnd = state.hwnd;
            let initial_theme = state.initial_ui_theme;
            let initial_font_prefs = state.initial_font_prefs.clone();
            drop(state);
            Some((hwnd, saved, initial_theme, initial_font_prefs))
        })
        .ok()
        .flatten();
    SETTINGS_HWND.store(0, Ordering::Release);
    handlers::clear_model_results();
    handlers::clear_mod_results();
    handlers::clear_update_results();
    handlers::clear_font_choices();
    let (hwnd, saved, initial_theme, initial_font_prefs) = info?;
    if !hwnd.is_invalid() {
        // SAFETY: 窗口句柄归当前 UI 线程独占管理。
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
    }
    if saved.is_some() {
        crate::ui::fonts::save_prefs();
    } else {
        let _ = theme::set_spec(initial_theme);
        crate::ui::fonts::apply_prefs(&initial_font_prefs);
    }
    saved
}

fn open_window(view: &SettingsView) -> io::Result<HWND> {
    if let Some(existing) = with_active(|s| s.hwnd)
        && !existing.is_invalid()
    {
        unsafe {
            let _ = ShowWindow(existing, SW_SHOWNORMAL);
            let _ = SetForegroundWindow(existing);
        }
        return Ok(existing);
    }
    init_common_controls();
    handlers::clear_model_results();
    handlers::clear_mod_results();
    handlers::clear_update_results();
    let session_id = NEXT_SESSION_ID.fetch_add(1, Ordering::Relaxed);
    let initial_ui_theme =
        whisker_render::ui::UiThemeSpec::parse(&view.ui_theme).unwrap_or_else(theme::spec);
    let _ = theme::set_spec(initial_ui_theme);
    let initial_font_prefs = crate::ui::fonts::export_prefs();
    let class = to_wide(DIALOG_CLASS);
    let title = to_wide("VooCat 设置");
    let (dpi, work) = cursor_dpi_and_work();
    let (outer_w, outer_h, min_outer_h, max_outer_h) = outer_bounds(dpi, work);
    let (x, y) = center_in_work(outer_w, outer_h, work);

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
                hwnd: HWND::default(),
                scroll_pane: HWND::default(),
                scroll: ScrollState::default(),
                pane_cache: None,
                outer_w,
                min_outer_h,
                max_outer_h,
                initial_ui_theme,
                initial_font_prefs,
                session_id,
                dpi,
                fonts: UiFonts::new(dpi),
                brushes: UiBrushes::new(),
                acrylic_enabled: false,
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
                pomo_preset: focus_rem::match_pomo_preset(
                    view.pomodoro_focus_mins,
                    view.pomodoro_break_mins,
                ),
                hovered_pomo_pill: None,
                hovered_weekday_pill: None,
                bedtime_hint_is_error: false,
                rem_mode: 0,
                rem_weekdays: vec![true; 7],
                rem_card_state: crate::ui::card_list::CardListState::default(),
                editing_rem_idx: None,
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
                update_seq: 0,
                update_busy: false,
                update_release: None,
            });
        });

        let hwnd = match CreateWindowExW(
            WIN_EX_STYLE,
            PCWSTR(class.as_ptr()),
            PCWSTR(title.as_ptr()),
            WIN_STYLE,
            x,
            y,
            outer_w,
            outer_h,
            None,
            None,
            Some(HINSTANCE(instance.0)),
            None,
        ) {
            Ok(h) => h,
            Err(e) => {
                let _ = finish_and_destroy();
                return Err(to_io(e));
            }
        };
        SETTINGS_HWND.store(hwnd.0 as isize, Ordering::Release);
        let scroll_pane =
            match create_scroll_pane(hwnd, HINSTANCE(instance.0), handlers::pane_handler) {
                Ok(p) => p,
                Err(e) => {
                    let _ = finish_and_destroy();
                    return Err(e);
                }
            };
        let acrylic = theme::apply_sidebar_acrylic(hwnd, scale_dpi(sidebar::SIDEBAR_W, dpi));
        with_active(|s| {
            s.hwnd = hwnd;
            s.scroll_pane = scroll_pane;
            s.acrylic_enabled = acrylic;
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
            populate_controls(hwnd, scroll_pane, HINSTANCE(instance.0), dpi, handles, view);
        }
        sync_host_layout(hwnd);
        theme::apply_tree_control_themes(hwnd);
        let _ = ShowWindow(hwnd, SW_SHOWNORMAL);
        let _ = SetForegroundWindow(hwnd);
        let acrylic = theme::apply_sidebar_acrylic(hwnd, scale_dpi(sidebar::SIDEBAR_W, dpi));
        with_active(|s| s.acrylic_enabled = acrylic);
        let _ = SetWindowPos(
            hwnd,
            None,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );
        Ok(hwnd)
    }
}

/// 非阻塞打开设置面板（主循环照常驱动宠物动画与交互），结果经 `poll_result()` 回收。
pub fn open_modeless(view: &SettingsView) -> io::Result<()> {
    let _ = open_window(view)?;
    Ok(())
}

/// 主消息泵调用：把滚轮优先路由给设置面板滚动视口，并转发 Tab/Enter/Esc 对话框导航。
pub(crate) fn is_dialog_message(msg: &mut MSG) -> bool {
    let raw = SETTINGS_HWND.load(Ordering::Relaxed);
    if raw == 0 {
        return false;
    }
    let hwnd = HWND(raw as *mut core::ffi::c_void);
    // SAFETY: `hwnd` 为当前 UI 线程打开中的设置窗口。
    unsafe {
        if !IsWindow(Some(hwnd)).as_bool() || !IsWindowVisible(hwnd).as_bool() {
            return false;
        }
        if msg.message == WM_MOUSEWHEEL && handlers::intercept_wheel(hwnd, msg) {
            return true;
        }
        IsDialogMessageW(hwnd, msg).as_bool()
    }
}

/// 主循环每帧轮询：设置面板关闭或保存后返回 `Some(Option<SettingsPatch>)` 并销毁窗口。
pub fn poll_result() -> Option<Option<SettingsPatch>> {
    let is_done = ACTIVE
        .try_with(|slot| {
            slot.try_borrow()
                .ok()
                .and_then(|g| g.as_ref().map(|s| s.done))
        })
        .ok()
        .flatten()
        .unwrap_or(false);
    if !is_done {
        return None;
    }
    Some(finish_and_destroy())
}

/// 进程退出时强制清理尚未关闭的非阻塞设置面板。
pub(crate) fn close() {
    if ACTIVE
        .try_with(|slot| slot.try_borrow().ok().is_some_and(|g| g.is_some()))
        .unwrap_or(false)
    {
        let _ = finish_and_destroy();
    }
}

/// 兼容旧调用方的模态打开入口（如需要同步返回时使用）。
pub fn show(view: &SettingsView) -> io::Result<Option<SettingsPatch>> {
    if ACTIVE.with(|slot| slot.borrow().is_some()) {
        return Ok(None);
    }
    let hwnd = open_window(view)?;
    let _guard = DialogGuard { hwnd };
    unsafe {
        let mut msg = MSG::default();
        while !ACTIVE.with(|slot| slot.borrow().as_ref().is_none_or(|s| s.done)) {
            let ret = GetMessageW(&mut msg, None, 0, 0);
            if ret.0 == 0 {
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
    }
    std::mem::forget(_guard);
    Ok(finish_and_destroy())
}
