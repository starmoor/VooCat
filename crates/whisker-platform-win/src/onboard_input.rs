//! 首次开箱的原生 Win32 可聚焦输入浮窗：第三幕鱼形铭牌取名条、第四幕呼叫喵星表单。
//! 故意不带 `WS_EX_NOACTIVATE`，保证中文输入法与键盘焦点可用，同时不影响宠物主窗的免抢焦点特性。
//! 句柄同步登记到原子变量，供 `focus::foreground` 排除，避免把自家输入窗记入应用时长统计。

use std::{
    cell::RefCell,
    sync::atomic::{AtomicIsize, Ordering},
};

use whisker_core::geom::Point;
use whisker_platform::onboard::{OnboardUiAction, OnboardUiMode};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, COLOR_WINDOW, CreateFontW, DEFAULT_CHARSET,
    DEFAULT_PITCH, DeleteObject, FF_DONTCARE, FW_NORMAL, GetSysColorBrush, HFONT,
    OUT_DEFAULT_PRECIS,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    BN_CLICKED, BS_DEFPUSHBUTTON, BS_PUSHBUTTON, CB_ADDSTRING, CB_GETCURSEL, CB_SETCURSEL,
    CBN_SELCHANGE, CBS_DROPDOWNLIST, CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW,
    DestroyWindow, EN_CHANGE, EN_SETFOCUS, ES_AUTOHSCROLL, ES_PASSWORD, GA_ROOTOWNER, GetAncestor,
    GetWindowTextLengthW, GetWindowTextW, HMENU, IDC_ARROW, IDCANCEL, IDOK, IsDialogMessageW,
    LoadCursorW, MSG, RegisterClassW, SW_HIDE, SW_SHOWNORMAL, SWP_NOZORDER, SendMessageW,
    SetWindowPos, SetWindowTextW, ShowWindow, WM_CLOSE, WM_COMMAND, WM_DESTROY, WM_SETFONT,
    WNDCLASSW, WS_BORDER, WS_CAPTION, WS_CHILD, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_OVERLAPPED,
    WS_SYSMENU, WS_TABSTOP, WS_VISIBLE,
};
use windows::core::{PCWSTR, w};

use crate::to_wide;

mod controls;
use controls::{child, set_text, toggle_custom_fields, wnd_proc};

const CLASS_NAME: PCWSTR = w!("VooCatOnboardInputWindow");

const ID_NAME_EDIT: isize = 3001;
const ID_NAME_OK: isize = IDOK.0 as isize;
const ID_NAME_SKIP: isize = IDCANCEL.0 as isize;
const ID_PLANET_COMBO: isize = 3010;
const ID_CONSOLE_BTN: isize = 3011;
const ID_KEY_EDIT: isize = 3012;
const ID_URL_EDIT: isize = 3013;
const ID_MODEL_EDIT: isize = 3014;
const ID_CALL_SUBMIT: isize = IDOK.0 as isize;
const ID_CALL_KEEP: isize = 3016;
const ID_CALL_SKIP: isize = IDCANCEL.0 as isize;

static ONBOARD_HWND: AtomicIsize = AtomicIsize::new(0);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActiveKind {
    Nameplate,
    Call,
}

struct OnboardWindow {
    hwnd: HWND,
    font: HFONT,
    kind: ActiveKind,
    hint_label: HWND,
    // Act 3
    name_edit: HWND,
    // Act 4
    planet_combo: HWND,
    console_btn: HWND,
    key_edit: HWND,
    url_label: HWND,
    url_edit: HWND,
    model_label: HWND,
    model_edit: HWND,
    call_btn: HWND,
    keep_btn: HWND,
}

thread_local! {
    static CLASS_REGISTERED: RefCell<bool> = const { RefCell::new(false) };
    static WINDOW: RefCell<Option<OnboardWindow>> = const { RefCell::new(None) };
    static ACTIONS: RefCell<Vec<OnboardUiAction>> = const { RefCell::new(Vec::new()) };
}

/// 判断给定窗口是否属于开箱输入窗（含子控件及下拉列表弹窗），用于前景监控过滤。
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

/// 供主消息泵转发回车、Esc 与 Tab 对话框导航（同时保留中文输入法选字回车）。
pub(crate) fn is_dialog_message(msg: &mut MSG) -> bool {
    let raw = ONBOARD_HWND.load(Ordering::Relaxed);
    if raw == 0 {
        return false;
    }
    let hwnd = HWND(raw as *mut core::ffi::c_void);
    // SAFETY: hwnd 为当前 UI 线程创建的有效开箱窗口句柄。
    unsafe { IsDialogMessageW(hwnd, msg).as_bool() }
}

/// 取走用户在开箱输入窗里产生的所有动作。
pub fn drain_actions() -> Vec<OnboardUiAction> {
    ACTIONS.with(|q| std::mem::take(&mut *q.borrow_mut()))
}

/// 销毁开箱输入窗及字体资源（在宠物主窗关闭时调用）。
pub fn destroy() {
    let old = WINDOW.with(|cell| cell.borrow_mut().take());
    ONBOARD_HWND.store(0, Ordering::Relaxed);
    if let Some(win) = old {
        // SAFETY: 句柄由本线程创建并独占持有，销毁前已从 thread_local 移出，避免重入借用冲突。
        unsafe {
            if !win.hwnd.is_invalid() {
                let _ = DestroyWindow(win.hwnd);
            }
            if !win.font.is_invalid() {
                let _ = DeleteObject(win.font.into());
            }
        }
    }
}

/// 按内核期望模式同步开箱输入窗（隐藏、第三幕取名或第四幕呼叫喵星）。
pub fn sync(mode: &OnboardUiMode) {
    match mode {
        OnboardUiMode::Hidden => {
            destroy();
        }
        OnboardUiMode::Nameplate { hint, anchor } => {
            ensure_window(ActiveKind::Nameplate, *anchor);
            let hint_label = WINDOW.with(|cell| cell.borrow().as_ref().map(|w| w.hint_label));
            if let Some(hint_label) = hint_label {
                set_text(hint_label, hint);
            }
        }
        OnboardUiMode::Call {
            busy,
            ask_keep,
            hint,
            anchor,
        } => {
            ensure_window(ActiveKind::Call, *anchor);
            let handles = WINDOW.with(|cell| {
                cell.borrow()
                    .as_ref()
                    .map(|w| (w.hint_label, w.call_btn, w.keep_btn))
            });
            if let Some((hint_label, call_btn, keep_btn)) = handles {
                set_text(hint_label, hint);
                // SAFETY: 控件句柄有效。
                unsafe {
                    let _ = EnableWindow(call_btn, !*busy);
                    let _ = ShowWindow(keep_btn, if *ask_keep { SW_SHOWNORMAL } else { SW_HIDE });
                    let _ = EnableWindow(keep_btn, *ask_keep && !*busy);
                }
            }
        }
    }
}

fn ensure_window(kind: ActiveKind, anchor: Point) {
    let need_rebuild = WINDOW.with(
        |cell| !matches!(cell.borrow().as_ref(), Some(w) if w.kind == kind && !w.hwnd.is_invalid()),
    );
    if !need_rebuild {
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
    let already = CLASS_REGISTERED.with(|c| *c.borrow());
    if already {
        return true;
    }
    // SAFETY: 标准 Win32 窗口类注册。
    let ok = unsafe {
        let wc = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wnd_proc),
            hInstance: hinst,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hbrBackground: GetSysColorBrush(COLOR_WINDOW),
            lpszClassName: CLASS_NAME,
            ..Default::default()
        };
        RegisterClassW(&wc) != 0
    };
    if ok {
        CLASS_REGISTERED.with(|c| *c.borrow_mut() = true);
    }
    ok
}

fn create_window(kind: ActiveKind, anchor: Point) -> Option<OnboardWindow> {
    // SAFETY: Win32 控件创建都在当前 UI 线程执行。
    unsafe {
        let hinst: HINSTANCE = GetModuleHandleW(None).ok()?.into();
        if !register_class(hinst) {
            return None;
        }
        let (w, h, title) = match kind {
            ActiveKind::Nameplate => (320, 130, "给小猫刻铭牌"),
            ActiveKind::Call => (360, 265, "呼叫喵星"),
        };
        let x = (anchor.x - (w - 192) / 2).max(16);
        let y = (anchor.y - h - 12).max(16);
        let title_w = to_wide(title);
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            CLASS_NAME,
            PCWSTR(title_w.as_ptr()),
            WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU,
            x,
            y,
            w,
            h,
            None,
            None,
            Some(hinst),
            None,
        )
        .ok()?;
        let face = to_wide("Microsoft YaHei UI");
        let font = CreateFontW(
            -14,
            0,
            0,
            0,
            FW_NORMAL.0 as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            CLEARTYPE_QUALITY,
            DEFAULT_PITCH.0 as u32 | FF_DONTCARE.0 as u32,
            PCWSTR(face.as_ptr()),
        );
        let mut win = OnboardWindow {
            hwnd,
            font,
            kind,
            hint_label: HWND::default(),
            name_edit: HWND::default(),
            planet_combo: HWND::default(),
            console_btn: HWND::default(),
            key_edit: HWND::default(),
            url_label: HWND::default(),
            url_edit: HWND::default(),
            model_label: HWND::default(),
            model_edit: HWND::default(),
            call_btn: HWND::default(),
            keep_btn: HWND::default(),
        };
        match kind {
            ActiveKind::Nameplate => {
                win.hint_label = child(
                    hwnd,
                    hinst,
                    font,
                    "STATIC",
                    "点铭牌开始刻",
                    12,
                    10,
                    286,
                    20,
                    0,
                    0,
                );
                win.name_edit = child(
                    hwnd,
                    hinst,
                    font,
                    "EDIT",
                    "",
                    12,
                    34,
                    286,
                    24,
                    WS_BORDER.0 | WS_TABSTOP.0 | ES_AUTOHSCROLL as u32,
                    ID_NAME_EDIT,
                );
                let _ = child(
                    hwnd,
                    hinst,
                    font,
                    "BUTTON",
                    "就是它",
                    12,
                    66,
                    136,
                    26,
                    WS_TABSTOP.0 | BS_DEFPUSHBUTTON as u32,
                    ID_NAME_OK,
                );
                let _ = child(
                    hwnd,
                    hinst,
                    font,
                    "BUTTON",
                    "先不取名",
                    162,
                    66,
                    136,
                    26,
                    WS_TABSTOP.0 | BS_PUSHBUTTON as u32,
                    ID_NAME_SKIP,
                );
            }
            ActiveKind::Call => {
                let _ = child(hwnd, hinst, font, "STATIC", "星球：", 12, 12, 48, 22, 0, 0);
                win.planet_combo = child(
                    hwnd,
                    hinst,
                    font,
                    "COMBOBOX",
                    "",
                    62,
                    10,
                    170,
                    120,
                    WS_TABSTOP.0 | CBS_DROPDOWNLIST as u32,
                    ID_PLANET_COMBO,
                );
                for label in ["智谱 GLM", "DeepSeek", "自定义"] {
                    let wide = to_wide(label);
                    SendMessageW(
                        win.planet_combo,
                        CB_ADDSTRING,
                        Some(WPARAM(0)),
                        Some(LPARAM(wide.as_ptr() as isize)),
                    );
                }
                SendMessageW(
                    win.planet_combo,
                    CB_SETCURSEL,
                    Some(WPARAM(0)),
                    Some(LPARAM(0)),
                );
                win.console_btn = child(
                    hwnd,
                    hinst,
                    font,
                    "BUTTON",
                    "还没有 key",
                    240,
                    10,
                    98,
                    24,
                    WS_TABSTOP.0 | BS_PUSHBUTTON as u32,
                    ID_CONSOLE_BTN,
                );
                let _ = child(hwnd, hinst, font, "STATIC", "暗号：", 12, 44, 48, 22, 0, 0);
                win.key_edit = child(
                    hwnd,
                    hinst,
                    font,
                    "EDIT",
                    "",
                    62,
                    42,
                    276,
                    24,
                    WS_BORDER.0 | WS_TABSTOP.0 | ES_AUTOHSCROLL as u32 | ES_PASSWORD as u32,
                    ID_KEY_EDIT,
                );
                win.url_label = child(hwnd, hinst, font, "STATIC", "地址：", 12, 76, 48, 22, 0, 0);
                win.url_edit = child(
                    hwnd,
                    hinst,
                    font,
                    "EDIT",
                    "",
                    62,
                    74,
                    276,
                    24,
                    WS_BORDER.0 | WS_TABSTOP.0 | ES_AUTOHSCROLL as u32,
                    ID_URL_EDIT,
                );
                win.model_label =
                    child(hwnd, hinst, font, "STATIC", "模型：", 12, 108, 48, 22, 0, 0);
                win.model_edit = child(
                    hwnd,
                    hinst,
                    font,
                    "EDIT",
                    "",
                    62,
                    106,
                    276,
                    24,
                    WS_BORDER.0 | WS_TABSTOP.0 | ES_AUTOHSCROLL as u32,
                    ID_MODEL_EDIT,
                );
                win.hint_label = child(hwnd, hinst, font, "STATIC", "", 12, 138, 326, 22, 0, 0);
                win.call_btn = child(
                    hwnd,
                    hinst,
                    font,
                    "BUTTON",
                    "呼叫",
                    12,
                    168,
                    96,
                    28,
                    WS_TABSTOP.0 | BS_DEFPUSHBUTTON as u32,
                    ID_CALL_SUBMIT,
                );
                win.keep_btn = child(
                    hwnd,
                    hinst,
                    font,
                    "BUTTON",
                    "先留着",
                    118,
                    168,
                    96,
                    28,
                    WS_TABSTOP.0 | BS_PUSHBUTTON as u32,
                    ID_CALL_KEEP,
                );
                let _ = child(
                    hwnd,
                    hinst,
                    font,
                    "BUTTON",
                    "以后再说",
                    224,
                    168,
                    114,
                    28,
                    WS_TABSTOP.0 | BS_PUSHBUTTON as u32,
                    ID_CALL_SKIP,
                );
                let _ = ShowWindow(win.keep_btn, SW_HIDE);
                toggle_custom_fields(&win, false);
                let _ = SetWindowPos(hwnd, None, x, y, w, h, SWP_NOZORDER);
            }
        }
        Some(win)
    }
}
