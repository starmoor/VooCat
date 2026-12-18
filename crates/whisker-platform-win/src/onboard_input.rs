//! 首次开箱的原生 Win32 可聚焦输入浮窗：第一幕便签编辑条、第三幕透明无边框铭牌 IME 焦点层、第四幕 80% 磨砂真圆角现代输入浮窗。
//! 故意不带 `WS_EX_NOACTIVATE`，保证中文输入法与键盘焦点可用，同时不影响宠物主窗的免抢焦点特性；第一幕以 `SW_SHOWNOACTIVATE` 弹出不抢焦点。
//! 句柄同步登记到原子变量，供 `focus::foreground` 排除，避免把自家输入窗记入应用时长统计。
//! 子模块导航：第三/四幕布局 `call_layout`、第一幕便签布局 `note_layout`、控件构建与布局 `controls`、自绘与消息处理 `handlers`、窗口创建与 GDI 资源 `window`。

use std::{
    cell::RefCell,
    sync::atomic::{AtomicIsize, Ordering},
};

use whisker_core::geom::Point;
use whisker_platform::onboard::{OnboardUiAction, OnboardUiMode};
use whisker_render::frame::Frame;
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::InvalidateRect;
use windows::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, GetFocus, SetFocus};
use windows::Win32::UI::WindowsAndMessaging::{
    BN_CLICKED, BS_OWNERDRAW, CBN_SELCHANGE, DefWindowProcW, DestroyWindow, EN_CHANGE,
    EN_KILLFOCUS, EN_SETFOCUS, ES_AUTOHSCROLL, ES_PASSWORD, GA_ROOTOWNER, GetAncestor,
    GetWindowRect, HideCaret, IDCANCEL, IDOK, IsDialogMessageW, IsWindow, MSG, SW_HIDE,
    SW_SHOWNOACTIVATE, SW_SHOWNORMAL, SWP_NOACTIVATE, SWP_NOZORDER, SetForegroundWindow,
    SetWindowPos, SetWindowTextW, ShowWindow, WINDOW_EX_STYLE, WINDOW_STYLE, WM_CLOSE, WM_COMMAND,
    WM_CTLCOLOREDIT, WM_CTLCOLORSTATIC, WM_DPICHANGED, WM_DRAWITEM, WM_ERASEBKGND, WM_LBUTTONDOWN,
    WM_NCDESTROY, WM_PAINT, WM_SETTINGCHANGE, WS_CHILD, WS_CLIPCHILDREN, WS_EX_LAYERED,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP, WS_TABSTOP, WS_VISIBLE,
};
use windows::core::{PCWSTR, w};

use crate::{
    to_wide,
    ui::{
        UiBrushes, UiFonts, apply_fonts_to_tree, clamp_to_work, invalidate_logical,
        outer_size_for_client, scale_dpi, theme, work_area_for_point,
    },
};

mod call_layout;
mod controls;
mod handlers;
mod note_layout;
mod window;
use call_layout::{
    CALL_H_CUSTOM, CALL_H_PRESET, CALL_W, NAME_H, NAME_W, call_footer, nameplate_shows_hint,
};
use note_layout::{NOTE_H, NOTE_W, breed_button_label, breed_index, format_age_tenths};
use window::{CallInputBrush, ColorKeyBrush, TitleFont, apply_call_round_region, create_window};

const CLASS_NAME: PCWSTR = w!("VooCatOnboardInputWindow");
/// 无边框浮窗样式：第三幕配合色键透明露出鱼形铭牌，第四幕配合真圆角裁切与 80% 磨砂背板。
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
const ID_MODEL_PICK_BTN: i32 = 3017;
const ID_MODEL_FETCH_BTN: i32 = 3018;
const ID_NOTE_BREED_BTN: i32 = 3020;
const ID_NOTE_AGE_EDIT: i32 = 3021;
const ID_NOTE_SHUFFLE_BTN: i32 = 3022;

static ONBOARD_HWND: AtomicIsize = AtomicIsize::new(0);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActiveKind {
    Package,
    Nameplate,
    Call,
}

const fn is_frosted(kind: ActiveKind) -> bool {
    matches!(kind, ActiveKind::Package | ActiveKind::Call)
}

const fn win_ex_style(kind: ActiveKind) -> WINDOW_EX_STYLE {
    match kind {
        ActiveKind::Nameplate => {
            WINDOW_EX_STYLE(WS_EX_TOPMOST.0 | WS_EX_TOOLWINDOW.0 | WS_EX_LAYERED.0)
        }
        ActiveKind::Package | ActiveKind::Call => {
            WINDOW_EX_STYLE(WS_EX_TOPMOST.0 | WS_EX_TOOLWINDOW.0)
        }
    }
}

struct OnboardWindow {
    hwnd: HWND,
    dpi: i32,
    fonts: UiFonts,
    title_font: TitleFont,
    brushes: UiBrushes,
    call_input_brush: CallInputBrush,
    key_brush: ColorKeyBrush,
    backdrop: Option<Frame>,
    last_call_frame: Option<Frame>,
    kind: ActiveKind,
    planet_sel: usize,
    custom: bool,
    focused_id: i32,
    last_hint: String,
    last_busy: bool,
    last_ask_keep: bool,
    last_models_seq: u64,
    models_loading: bool,
    models: Vec<String>,
    model_hint: String,
    // Act 1
    note_breed_idx: usize,
    note_age_tenths: u16,
    note_breed_label: String,
    note_syncing_age: bool,
    note_breed_btn: HWND,
    note_age_edit: HWND,
    note_shuffle_btn: HWND,
    // Act 3
    name_edit: HWND,
    name_ok: HWND,
    name_skip: HWND,
    // Act 4
    planet_seg: HWND,
    console_btn: HWND,
    key_edit: HWND,
    url_edit: HWND,
    model_edit: HWND,
    model_pick_btn: HWND,
    model_fetch_btn: HWND,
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
        ActiveKind::Package => (NOTE_W, NOTE_H),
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
        w.call_input_brush = CallInputBrush::new();
        w.last_call_frame = None;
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
            )
        });
        Some((w.hwnd, w.dpi, swap))
    })
    .flatten() else {
        return;
    };
    // SAFETY: 借用已释放，句柄为当前 UI 线程开箱输入窗。
    unsafe {
        if let Some((old_fonts, old_h, new_h, old_title)) = swap {
            apply_fonts_to_tree(hwnd, old_h, new_h, dpi);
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

/// 在不触发 `EN_CHANGE` 回环的前提下更新第一幕月龄输入框文本（调用期间不持有 `WINDOW` 借用）。
pub(super) fn set_note_age_text(edit: HWND, text: &str) {
    if edit.is_invalid() {
        return;
    }
    let _ = with_window_mut(|w| w.note_syncing_age = true);
    let wide = to_wide(text);
    // SAFETY: 句柄由当前 UI 线程创建且 `RefCell` 借用已释放。
    unsafe {
        let _ = SetWindowTextW(edit, PCWSTR(wide.as_ptr()));
    }
    let _ = with_window_mut(|w| w.note_syncing_age = false);
}

/// 按内核期望模式同步开箱输入窗（隐藏、第一幕便签条、第三幕透明铭牌取名层或第四幕 80% 磨砂现代呼叫浮窗）。
pub fn sync(mode: &OnboardUiMode) {
    match mode {
        OnboardUiMode::Hidden => destroy(),
        OnboardUiMode::Package {
            breed,
            breed_label,
            age_tenths,
            anchor,
        } => {
            ensure_window(ActiveKind::Package, *anchor);
            let idx = breed_index(breed);
            let btn_text = breed_button_label(breed_label, idx);
            let delta = with_window_mut(|w| {
                if w.kind != ActiveKind::Package {
                    return None;
                }
                w.note_breed_idx = idx;
                let breed_dirty = if w.note_breed_label != btn_text {
                    w.note_breed_label.clone_from(&btn_text);
                    Some((w.note_breed_btn, btn_text.clone()))
                } else {
                    None
                };
                let age_dirty = if w.note_age_tenths != *age_tenths {
                    w.note_age_tenths = *age_tenths;
                    Some((w.note_age_edit, format_age_tenths(*age_tenths)))
                } else {
                    None
                };
                Some((breed_dirty, age_dirty))
            })
            .flatten();
            if let Some((breed_dirty, age_dirty)) = delta {
                if let Some((btn, text)) = breed_dirty
                    && !btn.is_invalid()
                {
                    let wide = to_wide(&text);
                    // SAFETY: 句柄有效且无 `RefCell` 借用。
                    unsafe {
                        let _ = SetWindowTextW(btn, PCWSTR(wide.as_ptr()));
                        let _ = InvalidateRect(Some(btn), None, false);
                    }
                }
                if let Some((edit, text)) = age_dirty
                    && !edit.is_invalid()
                {
                    // SAFETY: `GetFocus` 仅查询当前线程焦点句柄；用户正在编辑时不覆盖。
                    let focused = unsafe { GetFocus() } == edit;
                    if !focused {
                        set_note_age_text(edit, &text);
                    }
                }
            }
        }
        OnboardUiMode::Nameplate { hint, anchor } => {
            ensure_window(ActiveKind::Nameplate, *anchor);
            // 第三幕所有提示语均已由小猫头上卡通气泡承载，铭牌下方永不显示方形原生文字框。
            let _ = nameplate_shows_hint(hint);
        }
        OnboardUiMode::Call {
            busy,
            ask_keep,
            hint,
            anchor,
            models,
        } => {
            ensure_window(ActiveKind::Call, *anchor);
            let delta = with_window_mut(|w| {
                let mut hint_dirty = None;
                if w.last_hint != *hint {
                    w.last_hint.clone_from(hint);
                    w.model_hint.clear();
                    hint_dirty = Some((w.hwnd, w.dpi, call_footer(w.custom).hint));
                }
                let mut models_btns = None;
                if models.seq != w.last_models_seq {
                    w.last_models_seq = models.seq;
                    w.models_loading = models.loading;
                    w.models.clone_from(&models.models);
                    w.model_hint.clone_from(&models.hint);
                    hint_dirty = Some((w.hwnd, w.dpi, call_footer(w.custom).hint));
                    models_btns = Some((
                        w.model_pick_btn,
                        w.model_fetch_btn,
                        w.models_loading,
                        !w.models.is_empty(),
                    ));
                }
                let btns = if w.last_busy != *busy || w.last_ask_keep != *ask_keep {
                    w.last_busy = *busy;
                    w.last_ask_keep = *ask_keep;
                    Some((w.call_btn, w.keep_btn, w.model_fetch_btn, w.models_loading))
                } else {
                    None
                };
                (hint_dirty, btns, models_btns)
            });
            if let Some((hint_dirty, btns, models_btns)) = delta {
                if let Some((hwnd, dpi, r)) = hint_dirty {
                    // SAFETY: 状态提示由 `WM_PAINT` 直接绘制在 80% 磨砂画布上，局部失效即可无闪烁更新。
                    unsafe { invalidate_logical(hwnd, dpi, r.x, r.y, r.w, r.h) };
                }
                if let Some((call_btn, keep_btn, fetch_btn, loading)) = btns {
                    // SAFETY: 控件句柄有效且无 RefCell 借用跨越 Win32 调用。
                    unsafe {
                        let _ = EnableWindow(call_btn, !*busy);
                        let _ =
                            ShowWindow(keep_btn, if *ask_keep { SW_SHOWNORMAL } else { SW_HIDE });
                        let _ = EnableWindow(keep_btn, *ask_keep && !*busy);
                        let _ = EnableWindow(fetch_btn, !*busy && !loading);
                    }
                }
                if let Some((pick_btn, fetch_btn, loading, has_models)) = models_btns {
                    unsafe {
                        controls::sync_model_buttons(
                            pick_btn,
                            fetch_btn,
                            loading || *busy,
                            loading,
                            has_models,
                        );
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
        let show_cmd = if kind == ActiveKind::Package {
            SW_SHOWNOACTIVATE
        } else {
            SW_SHOWNORMAL
        };
        // SAFETY: 新建窗口句柄有效；第一幕免抢焦点弹出，第三幕打开即自动聚焦隐形 EDIT。
        unsafe {
            let _ = ShowWindow(hwnd, show_cmd);
            if let Some(edit) = focus_edit {
                let _ = SetForegroundWindow(hwnd);
                let _ = SetFocus(Some(edit));
                let _ = HideCaret(Some(edit));
            }
        }
    }
}
