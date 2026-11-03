//! 首次开箱的原生 Win32 可聚焦输入浮窗：第三幕透明无边框铭牌 IME 焦点层、第四幕 macOS 15 Sequoia Sheet 呼叫窗。
//! 故意不带 `WS_EX_NOACTIVATE`，保证中文输入法与键盘焦点可用，同时不影响宠物主窗的免抢焦点特性。
//! 句柄同步登记到原子变量，供 `focus::foreground` 排除，避免把自家输入窗记入应用时长统计。
//! 子模块导航：布局几何 `call_layout`、控件构建与布局 `controls`、自绘与消息处理 `handlers`。

use std::{
    cell::RefCell,
    sync::atomic::{AtomicIsize, Ordering},
};

use whisker_core::geom::Point;
use whisker_platform::onboard::{OnboardUiAction, OnboardUiMode};
use whisker_render::frame::Frame;
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, CreateSolidBrush, DEFAULT_PITCH, DeleteObject,
    FF_DONTCARE, HBRUSH, HFONT, HGDIOBJ, OUT_DEFAULT_PRECIS,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, SetFocus};
use windows::Win32::UI::WindowsAndMessaging::{
    BN_CLICKED, BS_OWNERDRAW, CBN_SELCHANGE, CS_HREDRAW, CS_VREDRAW, CreateWindowExW,
    DefWindowProcW, DestroyWindow, EN_CHANGE, EN_KILLFOCUS, EN_SETFOCUS, ES_AUTOHSCROLL,
    ES_PASSWORD, GA_ROOTOWNER, GetAncestor, GetWindowRect, HideCaret, IDCANCEL, IDOK,
    IsDialogMessageW, IsWindow, LWA_COLORKEY, MSG, SW_HIDE, SW_SHOWNORMAL, SWP_NOACTIVATE,
    SWP_NOZORDER, SetForegroundWindow, SetLayeredWindowAttributes, SetWindowPos, SetWindowTextW,
    ShowWindow, WINDOW_EX_STYLE, WINDOW_STYLE, WM_CLOSE, WM_COMMAND, WM_CTLCOLOREDIT,
    WM_CTLCOLORSTATIC, WM_DPICHANGED, WM_DRAWITEM, WM_ERASEBKGND, WM_LBUTTONDOWN, WM_NCDESTROY,
    WM_PAINT, WM_SETTINGCHANGE, WS_CHILD, WS_CLIPCHILDREN, WS_EX_LAYERED, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP, WS_TABSTOP, WS_VISIBLE,
};
use windows::core::{PCWSTR, w};

use crate::{
    to_wide,
    ui::{
        UiBrushes, UiFonts, apply_fonts_to_tree, apply_window_chrome, clamp_to_work, dpi_for_point,
        fonts, init_common_controls, outer_size_for_client, scale_dpi, set_child_font, theme,
        work_area_for_point,
    },
};

mod call_layout;
mod controls;
mod handlers;
use call_layout::{CALL_H_CUSTOM, CALL_H_PRESET, CALL_W, NAME_H, NAME_W};
use controls::{build_children, set_text};
use handlers::wnd_proc;

const CLASS_NAME: PCWSTR = w!("VooCatOnboardInputWindow");
/// 无边框浮窗样式：第三幕配合色键透明露出鱼形铭牌，第四幕配合 DWM 圆角与毛玻璃背板。
const WIN_STYLE: WINDOW_STYLE = WINDOW_STYLE(WS_POPUP.0 | WS_CLIPCHILDREN.0);
/// 第三幕透明抠像色键（品红 RGB(255, 0, 255) -> COLORREF 0x00FF00FF）。
const NAMEPLATE_COLOR_KEY: u32 = 0x00FF_00FF;
const NAMEPLATE_COLOR_KEY_RGBA: [u8; 4] = [255, 0, 255, 255];

const ID_NAME_EDIT: i32 = 3001;
const ID_PLANET_SEG: i32 = 3010;
const ID_CONSOLE_BTN: i32 = 3011;
const ID_KEY_EDIT: i32 = 3012;
const ID_URL_EDIT: i32 = 3013;
const ID_MODEL_EDIT: i32 = 3014;
const ID_CALL_KEEP: i32 = 3016;

static ONBOARD_HWND: AtomicIsize = AtomicIsize::new(0);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActiveKind {
    Nameplate,
    Call,
}

const fn win_ex_style(kind: ActiveKind) -> WINDOW_EX_STYLE {
    match kind {
        ActiveKind::Nameplate => {
            WINDOW_EX_STYLE(WS_EX_TOPMOST.0 | WS_EX_TOOLWINDOW.0 | WS_EX_LAYERED.0)
        }
        ActiveKind::Call => WINDOW_EX_STYLE(WS_EX_TOPMOST.0 | WS_EX_TOOLWINDOW.0),
    }
}

struct ColorKeyBrush(HBRUSH);

impl ColorKeyBrush {
    fn new() -> Self {
        // SAFETY: 创建独占纯色画刷用于第三幕透明抠像底色，析构时释放。
        Self(unsafe { CreateSolidBrush(COLORREF(NAMEPLATE_COLOR_KEY)) })
    }
}

impl Drop for ColorKeyBrush {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: 句柄归本结构体独占。
            unsafe {
                let _ = DeleteObject(HGDIOBJ(self.0.0));
            }
        }
    }
}

/// 第四幕 Sheet 主标题专用 17px Semibold 字体，随结构体释放自动销毁。
struct TitleFont(HFONT);

impl TitleFont {
    fn new(dpi: i32) -> Self {
        let face = fonts::active_face();
        // SAFETY: 句柄由本结构体独占管理。
        let h = unsafe {
            crate::create_font(
                &face,
                -scale_dpi(17, dpi),
                600,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                CLEARTYPE_QUALITY,
                DEFAULT_PITCH.0 as u32 | FF_DONTCARE.0 as u32,
            )
        };
        Self(h)
    }
}

impl Drop for TitleFont {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: 句柄归本结构体独占。
            unsafe {
                let _ = DeleteObject(HGDIOBJ(self.0.0));
            }
        }
    }
}

struct OnboardWindow {
    hwnd: HWND,
    dpi: i32,
    fonts: UiFonts,
    title_font: TitleFont,
    brushes: UiBrushes,
    key_brush: ColorKeyBrush,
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
    title_label: HWND,
    subtitle_label: HWND,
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
            let old_title = std::mem::replace(&mut w.title_font, TitleFont::new(w.dpi));
            (
                std::mem::replace(&mut w.fonts, next),
                old_h,
                new_h,
                old_title,
                w.title_label,
                w.title_font.0,
            )
        });
        Some((w.hwnd, w.dpi, swap))
    })
    .flatten() else {
        return;
    };
    // SAFETY: 借用已释放，句柄为当前 UI 线程开箱输入窗。
    unsafe {
        if let Some((old_fonts, old_h, new_h, old_title, title_label, new_title_h)) = swap {
            apply_fonts_to_tree(hwnd, old_h, new_h, dpi);
            set_child_font(title_label, new_title_h);
            drop(old_fonts);
            drop(old_title);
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

/// 第三幕铭牌输入窗口拉到前台并把键盘焦点与光标（置于文本末尾）切回 `name_edit`。
pub fn focus_nameplate() {
    const EM_SETSEL_MSG: u32 = 0x00B1;
    let target = with_window(|w| {
        (w.kind == ActiveKind::Nameplate && !w.hwnd.is_invalid() && !w.name_edit.is_invalid())
            .then_some((w.hwnd, w.name_edit))
    })
    .flatten();
    let Some((hwnd, edit)) = target else {
        return;
    };
    // SAFETY: 句柄均由当前 UI 线程创建并确认有效，调用前已释放 RefCell 借用。
    unsafe {
        if !IsWindow(Some(hwnd)).as_bool() || !IsWindow(Some(edit)).as_bool() {
            return;
        }
        let _ = SetForegroundWindow(hwnd);
        let _ = SetFocus(Some(edit));
        let _ = HideCaret(Some(edit));
        let len =
            windows::Win32::UI::WindowsAndMessaging::GetWindowTextLengthW(edit).max(0) as usize;
        windows::Win32::UI::WindowsAndMessaging::SendMessageW(
            edit,
            EM_SETSEL_MSG,
            Some(WPARAM(len)),
            Some(LPARAM(len as isize)),
        );
    }
}

/// 销毁开箱输入窗及关联字体/画刷资源（在宠物主窗关闭时调用）。
pub fn destroy() {
    let old = WINDOW
        .try_with(|cell| cell.try_borrow_mut().ok().and_then(|mut g| g.take()))
        .ok()
        .flatten();
    ONBOARD_HWND.store(0, Ordering::Relaxed);
    if let Some(win) = old {
        if !win.hwnd.is_invalid() {
            // SAFETY: 句柄由本线程创建并独占持有，且已从 thread_local 移出。
            unsafe {
                let _ = DestroyWindow(win.hwnd);
            }
        }
        drop(win);
    }
}

/// 按内核期望模式同步开箱输入窗（隐藏、第三幕透明铭牌取名层或第四幕 macOS 15 呼叫 Sheet）。
pub fn sync(mode: &OnboardUiMode) {
    match mode {
        OnboardUiMode::Hidden => destroy(),
        OnboardUiMode::Nameplate { hint, anchor } => {
            ensure_window(ActiveKind::Nameplate, *anchor);
            let show_hint = !hint.is_empty() && hint != "点铭牌开始刻";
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
                set_text(label, if show_hint { hint } else { "" });
                // SAFETY: 仅在出现校验警告时展示窄提示条，常态保持隐藏以免遮挡铭牌。
                unsafe {
                    let _ = ShowWindow(label, if show_hint { SW_SHOWNORMAL } else { SW_HIDE });
                }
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
        let (hwnd, focus_edit) = (
            win.hwnd,
            (kind == ActiveKind::Nameplate).then_some(win.name_edit),
        );
        WINDOW.with(|cell| *cell.borrow_mut() = Some(win));
        // SAFETY: 新建窗口句柄有效；第三幕打开即自动聚焦隐形 EDIT 以直接打字刻铭牌。
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOWNORMAL);
            if let Some(edit) = focus_edit {
                let _ = SetForegroundWindow(hwnd);
                let _ = SetFocus(Some(edit));
                let _ = HideCaret(Some(edit));
            }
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

fn place_near_anchor(kind: ActiveKind, anchor: Point, ow: i32, oh: i32, dpi: i32) -> (i32, i32) {
    let work = work_area_for_point(anchor.x, anchor.y);
    let pet_w = scale_dpi(192, dpi);
    let pet_h = scale_dpi(288, dpi);
    let raw_x = anchor.x.saturating_add((pet_w - ow) / 2);
    let raw_y = match kind {
        // 第三幕直接对齐鱼形铭牌区 (96, 52)，按钮落在铭牌下沿、不遮挡下方纸箱。
        ActiveKind::Nameplate => anchor.y.saturating_add(scale_dpi(18, dpi)),
        ActiveKind::Call => {
            let gap = scale_dpi(12, dpi);
            let above = anchor.y.saturating_sub(oh).saturating_sub(gap);
            if above >= work.top + scale_dpi(8, dpi) {
                above
            } else {
                anchor.y.saturating_add(pet_h).saturating_add(gap)
            }
        }
    };
    clamp_to_work(raw_x, raw_y, ow, oh, work)
}

fn create_window(kind: ActiveKind, anchor: Point) -> Option<OnboardWindow> {
    init_common_controls();
    let dpi = dpi_for_point(anchor.x, anchor.y);
    let ex_style = win_ex_style(kind);
    let (cw, ch) = client_size(kind, false);
    let (ow, oh) = outer_size_for_client(cw, ch, WIN_STYLE, ex_style, dpi);
    let (x, y) = place_near_anchor(kind, anchor, ow, oh, dpi);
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
            ex_style,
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
        let backdrop = match kind {
            ActiveKind::Nameplate => {
                let _ = SetLayeredWindowAttributes(
                    hwnd,
                    COLORREF(NAMEPLATE_COLOR_KEY),
                    0,
                    LWA_COLORKEY,
                );
                None
            }
            ActiveKind::Call => {
                apply_window_chrome(hwnd);
                theme::capture_blurred_backdrop(hwnd, dpi)
            }
        };
        let mut win = OnboardWindow {
            hwnd,
            dpi,
            fonts: UiFonts::new(dpi),
            title_font: TitleFont::new(dpi),
            brushes: UiBrushes::new(),
            key_brush: ColorKeyBrush::new(),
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
            title_label: HWND::default(),
            subtitle_label: HWND::default(),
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
