//! 首次开箱的原生 Win32 可聚焦输入浮窗：第三幕鱼形铭牌取名条、第四幕呼叫喵星表单。
//! 故意不带 `WS_EX_NOACTIVATE`，保证中文输入法与键盘焦点可用，同时不影响宠物主窗的免抢焦点特性。
//! 句柄同步登记到原子变量，供 `focus::foreground` 排除，避免把自家输入窗记入应用时长统计。
//! 子模块导航：控件构建与布局 `controls`、自绘与消息处理 `handlers`。

use std::{
    cell::RefCell,
    sync::atomic::{AtomicIsize, Ordering},
};

use whisker_core::geom::Point;
use whisker_platform::onboard::{OnboardUiAction, OnboardUiMode};
use whisker_render::frame::Frame;
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::HBRUSH;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    BN_CLICKED, BS_OWNERDRAW, CBN_SELCHANGE, CS_HREDRAW, CS_VREDRAW, CreateWindowExW,
    DefWindowProcW, DestroyWindow, EN_CHANGE, EN_KILLFOCUS, EN_SETFOCUS, ES_AUTOHSCROLL,
    ES_PASSWORD, GA_ROOTOWNER, GetAncestor, GetWindowRect, IDCANCEL, IDOK, IsDialogMessageW,
    IsWindow, MSG, SW_HIDE, SW_SHOWNORMAL, SWP_NOACTIVATE, SWP_NOZORDER, SetWindowPos,
    SetWindowTextW, ShowWindow, WINDOW_EX_STYLE, WINDOW_STYLE, WM_CLOSE, WM_COMMAND,
    WM_CTLCOLOREDIT, WM_CTLCOLORSTATIC, WM_DPICHANGED, WM_DRAWITEM, WM_ERASEBKGND, WM_LBUTTONDOWN,
    WM_NCDESTROY, WM_PAINT, WM_SETTINGCHANGE, WS_CAPTION, WS_CHILD, WS_CLIPCHILDREN,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_OVERLAPPED, WS_SYSMENU, WS_TABSTOP, WS_VISIBLE,
};
use windows::core::{PCWSTR, w};

use crate::{
    to_wide,
    ui::{
        UiBrushes, UiFonts, apply_fonts_to_tree, apply_window_chrome, clamp_to_work, dpi_for_point,
        init_common_controls, outer_size_for_client, scale_dpi, theme, work_area_for_point,
    },
};

mod controls;
mod handlers;
use controls::{build_children, set_text};
use handlers::wnd_proc;

const CLASS_NAME: PCWSTR = w!("VooCatOnboardInputWindow");
const WIN_STYLE: WINDOW_STYLE =
    WINDOW_STYLE(WS_OVERLAPPED.0 | WS_CAPTION.0 | WS_SYSMENU.0 | WS_CLIPCHILDREN.0);
const WIN_EX_STYLE: WINDOW_EX_STYLE = WINDOW_EX_STYLE(WS_EX_TOPMOST.0 | WS_EX_TOOLWINDOW.0);

const ID_NAME_EDIT: i32 = 3001;
const ID_PLANET_SEG: i32 = 3010;
const ID_CONSOLE_BTN: i32 = 3011;
const ID_KEY_EDIT: i32 = 3012;
const ID_URL_EDIT: i32 = 3013;
const ID_MODEL_EDIT: i32 = 3014;
const ID_CALL_KEEP: i32 = 3016;

const NAME_W: i32 = 344;
const NAME_H: i32 = 138;
const CALL_W: i32 = 384;
const CALL_H_PRESET: i32 = 188;
const CALL_H_CUSTOM: i32 = 264;

static ONBOARD_HWND: AtomicIsize = AtomicIsize::new(0);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActiveKind {
    Nameplate,
    Call,
}

struct OnboardWindow {
    hwnd: HWND,
    dpi: i32,
    fonts: UiFonts,
    brushes: UiBrushes,
    backdrop: Option<Frame>,
    kind: ActiveKind,
    custom: bool,
    focused_id: i32,
    last_hint: String,
    last_busy: bool,
    last_ask_keep: bool,
    hint_label: HWND,
    // Act 3
    name_edit: HWND,
    name_ok: HWND,
    name_skip: HWND,
    // Act 4
    planet_label: HWND,
    planet_seg: HWND,
    console_btn: HWND,
    key_label: HWND,
    key_edit: HWND,
    url_label: HWND,
    url_edit: HWND,
    model_label: HWND,
    model_edit: HWND,
    call_btn: HWND,
    keep_btn: HWND,
    skip_btn: HWND,
}

thread_local! {
    static WINDOW: RefCell<Option<OnboardWindow>> = const { RefCell::new(None) };
    static ACTIONS: RefCell<Vec<OnboardUiAction>> = const { RefCell::new(Vec::new()) };
}

fn with_window<R>(f: impl FnOnce(&OnboardWindow) -> R) -> Option<R> {
    WINDOW
        .try_with(|c| c.try_borrow().ok().and_then(|g| g.as_ref().map(f)))
        .ok()
        .flatten()
}

fn with_window_mut<R>(f: impl FnOnce(&mut OnboardWindow) -> R) -> Option<R> {
    WINDOW
        .try_with(|c| c.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
        .ok()
        .flatten()
}

fn client_size(kind: ActiveKind, custom: bool) -> (i32, i32) {
    match kind {
        ActiveKind::Nameplate => (NAME_W, NAME_H),
        ActiveKind::Call => (CALL_W, if custom { CALL_H_CUSTOM } else { CALL_H_PRESET }),
    }
}

/// 判断给定窗口是否属于开箱输入窗（含子控件），用于前景监控过滤。
pub fn is_onboard_window(hwnd: HWND) -> bool {
    let raw = ONBOARD_HWND.load(Ordering::Relaxed);
    if raw == 0 || hwnd.is_invalid() {
        return false;
    }
    if hwnd.0 as isize == raw {
        return true;
    }
    // SAFETY: GetAncestor 仅读取窗口所有者链。
    unsafe { GetAncestor(hwnd, GA_ROOTOWNER) }.0 as isize == raw
}

/// 系统主题或 UI 字体切换时热更新当前打开的开箱输入窗。
pub(crate) fn refresh_appearance(font_changed: bool) {
    let Some((hwnd, dpi, swap)) = with_window_mut(|w| {
        if w.hwnd.is_invalid() {
            return None;
        }
        w.brushes = UiBrushes::new();
        w.backdrop = None;
        let swap = font_changed.then(|| {
            let old_h = w.fonts.handles();
            let next = UiFonts::new(w.dpi);
            let new_h = next.handles();
            (std::mem::replace(&mut w.fonts, next), old_h, new_h)
        });
        Some((w.hwnd, w.dpi, swap))
    })
    .flatten() else {
        return;
    };
    // SAFETY: 借用已释放，句柄为当前 UI 线程开箱输入窗。
    unsafe {
        if let Some((old_fonts, old_h, new_h)) = swap {
            apply_fonts_to_tree(hwnd, old_h, new_h, dpi);
            drop(old_fonts);
        }
        theme::apply_tree_control_themes(hwnd);
        theme::redraw_window_tree(hwnd);
    }
}

/// 供主消息泵转发回车、Esc 与 Tab 对话框导航（同时保留中文输入法选字回车）。
pub(crate) fn is_dialog_message(msg: &mut MSG) -> bool {
    let raw = ONBOARD_HWND.load(Ordering::Relaxed);
    if raw == 0 {
        return false;
    }
    let hwnd = HWND(raw as *mut core::ffi::c_void);
    // SAFETY: 先确认句柄仍然有效再转发对话框消息。
    unsafe { IsWindow(Some(hwnd)).as_bool() && IsDialogMessageW(hwnd, msg).as_bool() }
}

/// 取走用户在开箱输入窗里产生的所有动作。
pub fn drain_actions() -> Vec<OnboardUiAction> {
    ACTIONS
        .try_with(|q| {
            q.try_borrow_mut()
                .map(|mut g| std::mem::take(&mut *g))
                .unwrap_or_default()
        })
        .unwrap_or_default()
}

/// 销毁开箱输入窗及关联字体/画刷资源（在宠物主窗关闭时调用）。
pub fn destroy() {
    let old = WINDOW
        .try_with(|cell| cell.try_borrow_mut().ok().and_then(|mut g| g.take()))
        .ok()
        .flatten();
    ONBOARD_HWND.store(0, Ordering::Relaxed);
    if let Some(win) = old {
        // 先销毁窗口与全部子控件，再随 `win` 析构释放字体与画刷，避免子控件引用悬空句柄。
        if !win.hwnd.is_invalid() {
            // SAFETY: 句柄由本线程创建并独占持有，且已从 thread_local 移出。
            unsafe {
                let _ = DestroyWindow(win.hwnd);
            }
        }
        drop(win);
    }
}

/// 按内核期望模式同步开箱输入窗（隐藏、第三幕取名或第四幕呼叫喵星）。
pub fn sync(mode: &OnboardUiMode) {
    match mode {
        OnboardUiMode::Hidden => destroy(),
        OnboardUiMode::Nameplate { hint, anchor } => {
            ensure_window(ActiveKind::Nameplate, *anchor);
            let target = with_window_mut(|w| {
                if w.last_hint == *hint {
                    None
                } else {
                    w.last_hint.clone_from(hint);
                    Some(w.hint_label)
                }
            })
            .flatten();
            if let Some(label) = target {
                set_text(label, hint);
            }
        }
        OnboardUiMode::Call {
            busy,
            ask_keep,
            hint,
            anchor,
        } => {
            ensure_window(ActiveKind::Call, *anchor);
            let delta = with_window_mut(|w| {
                let hint_h = if w.last_hint != *hint {
                    w.last_hint.clone_from(hint);
                    Some(w.hint_label)
                } else {
                    None
                };
                let btns = if w.last_busy != *busy || w.last_ask_keep != *ask_keep {
                    w.last_busy = *busy;
                    w.last_ask_keep = *ask_keep;
                    Some((w.call_btn, w.keep_btn))
                } else {
                    None
                };
                (hint_h, btns)
            });
            if let Some((hint_h, btns)) = delta {
                if let Some(label) = hint_h {
                    set_text(label, hint);
                }
                if let Some((call_btn, keep_btn)) = btns {
                    // SAFETY: 控件句柄有效且无 RefCell 借用跨越 Win32 调用。
                    unsafe {
                        let _ = EnableWindow(call_btn, !*busy);
                        let _ =
                            ShowWindow(keep_btn, if *ask_keep { SW_SHOWNORMAL } else { SW_HIDE });
                        let _ = EnableWindow(keep_btn, *ask_keep && !*busy);
                    }
                }
            }
        }
    }
}

fn ensure_window(kind: ActiveKind, anchor: Point) {
    let alive = with_window(|w| {
        // SAFETY: 仅查询句柄是否仍有效。
        w.kind == kind && !w.hwnd.is_invalid() && unsafe { IsWindow(Some(w.hwnd)).as_bool() }
    })
    .unwrap_or(false);
    if alive {
        return;
    }
    destroy();
    if let Some(win) = create_window(kind, anchor) {
        ONBOARD_HWND.store(win.hwnd.0 as isize, Ordering::Relaxed);
        let hwnd = win.hwnd;
        WINDOW.with(|cell| *cell.borrow_mut() = Some(win));
        // SAFETY: 新建窗口句柄有效。
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOWNORMAL);
        }
    }
}

fn register_class(hinst: HINSTANCE) -> bool {
    // SAFETY: 标准 Win32 窗口类注册，背景由 `WM_PAINT` 完整填充。
    unsafe {
        crate::register_window_class(
            CLASS_NAME,
            hinst,
            CS_HREDRAW | CS_VREDRAW,
            Some(wnd_proc),
            HBRUSH::default(),
        )
        .is_ok()
    }
}

fn place_near_anchor(anchor: Point, ow: i32, oh: i32, dpi: i32) -> (i32, i32) {
    let work = work_area_for_point(anchor.x, anchor.y);
    let pet_w = scale_dpi(192, dpi);
    let pet_h = scale_dpi(288, dpi);
    let gap = scale_dpi(12, dpi);
    let raw_x = anchor.x.saturating_add((pet_w - ow) / 2);
    let above_y = anchor.y.saturating_sub(oh).saturating_sub(gap);
    let raw_y = if above_y >= work.top + scale_dpi(8, dpi) {
        above_y
    } else {
        anchor.y.saturating_add(pet_h).saturating_add(gap)
    };
    clamp_to_work(raw_x, raw_y, ow, oh, work)
}

fn create_window(kind: ActiveKind, anchor: Point) -> Option<OnboardWindow> {
    init_common_controls();
    let dpi = dpi_for_point(anchor.x, anchor.y);
    let (cw, ch) = client_size(kind, false);
    let (ow, oh) = outer_size_for_client(cw, ch, WIN_STYLE, WIN_EX_STYLE, dpi);
    let (x, y) = place_near_anchor(anchor, ow, oh, dpi);
    let title = match kind {
        ActiveKind::Nameplate => "给小猫刻铭牌",
        ActiveKind::Call => "呼叫喵星",
    };
    let title_w = to_wide(title);
    // SAFETY: Win32 控件创建都在当前 UI 线程执行。
    unsafe {
        let hinst: HINSTANCE = GetModuleHandleW(None).ok()?.into();
        if !register_class(hinst) {
            return None;
        }
        let hwnd = CreateWindowExW(
            WIN_EX_STYLE,
            CLASS_NAME,
            PCWSTR(title_w.as_ptr()),
            WIN_STYLE,
            x,
            y,
            ow,
            oh,
            None,
            None,
            Some(hinst),
            None,
        )
        .ok()?;
        apply_window_chrome(hwnd);
        let backdrop = theme::capture_blurred_backdrop(hwnd, dpi);
        let mut win = OnboardWindow {
            hwnd,
            dpi,
            fonts: UiFonts::new(dpi),
            brushes: UiBrushes::new(),
            backdrop,
            kind,
            custom: false,
            focused_id: 0,
            last_hint: String::new(),
            last_busy: false,
            last_ask_keep: false,
            hint_label: HWND::default(),
            name_edit: HWND::default(),
            name_ok: HWND::default(),
            name_skip: HWND::default(),
            planet_label: HWND::default(),
            planet_seg: HWND::default(),
            console_btn: HWND::default(),
            key_label: HWND::default(),
            key_edit: HWND::default(),
            url_label: HWND::default(),
            url_edit: HWND::default(),
            model_label: HWND::default(),
            model_edit: HWND::default(),
            call_btn: HWND::default(),
            keep_btn: HWND::default(),
            skip_btn: HWND::default(),
        };
        build_children(&mut win, hinst);
        theme::apply_tree_control_themes(hwnd);
        Some(win)
    }
}
